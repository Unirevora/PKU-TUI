"""Exercise a standalone release without focusing a window or using real credentials."""
import ctypes as c
from ctypes import wintypes as w
from contextlib import ExitStack, contextmanager
import msvcrt
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time


class StartupInfoEx(c.Structure):
    _fields_ = [
        ("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR), ("title", w.LPWSTR),
        ("geometry_and_flags", w.DWORD * 8), ("show", w.WORD), ("reserved_size", w.WORD),
        ("reserved_bytes", w.LPVOID), ("stdin", w.HANDLE), ("stdout", w.HANDLE),
        ("stderr", w.HANDLE), ("attributes", w.LPVOID),
    ]


class ProcessInfo(c.Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]


kernel = c.WinDLL("kernel32", use_last_error=True)


def api(name, result, *args):
    fn = getattr(kernel, name)
    fn.restype, fn.argtypes = result, args
    return fn


create_pty = api("CreatePseudoConsole", c.c_long, w.DWORD, w.HANDLE, w.HANDLE, w.DWORD,
                 c.POINTER(w.HANDLE))
close_pty = api("ClosePseudoConsole", None, w.HANDLE)
init_attrs = api("InitializeProcThreadAttributeList", w.BOOL, w.LPVOID, w.DWORD, w.DWORD,
                 c.POINTER(c.c_size_t))
set_attr = api("UpdateProcThreadAttribute", w.BOOL, w.LPVOID, w.DWORD, c.c_size_t, w.LPVOID,
               c.c_size_t, w.LPVOID, w.LPVOID)
delete_attrs = api("DeleteProcThreadAttributeList", None, w.LPVOID)
create_process = api("CreateProcessW", w.BOOL, w.LPCWSTR, w.LPWSTR, w.LPVOID, w.LPVOID,
                     w.BOOL, w.DWORD, w.LPVOID, w.LPCWSTR, c.POINTER(StartupInfoEx),
                     c.POINTER(ProcessInfo))
close_handle = api("CloseHandle", w.BOOL, w.HANDLE)
get_std = api("GetStdHandle", w.HANDLE, w.DWORD)
set_std = api("SetStdHandle", w.BOOL, w.DWORD, w.HANDLE)
wait = api("WaitForSingleObject", w.DWORD, w.HANDLE, w.DWORD)
get_code = api("GetExitCodeProcess", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))
terminate = api("TerminateProcess", w.BOOL, w.HANDLE, w.UINT)
PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE = 0x20016
EXTENDED_STARTUPINFO_PRESENT = 0x80000
ANSI = re.compile(rb"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*?\x07)")


def checked(ok):
    if not ok:
        raise c.WinError(c.get_last_error())


def observe_mode(command):
    """Keep one console client alive across the TUI's exit, just like a shell."""
    get_mode = api("GetConsoleMode", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))

    def mode():
        result = w.DWORD()
        checked(get_mode(get_std(-10), c.byref(result)))
        return result.value

    before = mode()
    code = subprocess.call(command)
    after = mode()
    if before != after:
        raise AssertionError(f"console input mode changed from {before:#x} to {after:#x}")
    return code


class Session:
    def __init__(self, writer, reader):
        self.writer = writer
        self.reader = reader
        self.data = bytearray()
        self.updated = threading.Condition()
        self.process = ProcessInfo()

    def drain(self):
        # ClosePseudoConsole may itself emit output. Drain until it closes the pipe.
        while chunk := os.read(self.reader, 65536):
            with self.updated:
                self.data.extend(chunk)
                self.updated.notify_all()

    def step(self, keys, *expected):
        """Wait only for output produced by this action, never an earlier frame."""
        with self.updated:
            offset = len(self.data) if keys else 0
            if keys:
                packet = keys.encode("utf-8")
                if os.write(self.writer, packet) != len(packet):
                    raise RuntimeError("partial ConPTY input")
            deadline = time.monotonic() + 10
            while True:
                raw = self.data[offset:]
                text = ANSI.sub(b"", raw).decode("utf-8", "replace")
                if all(needle in text for needle in expected):
                    return
                remaining = deadline - time.monotonic()
                if remaining <= 0 or wait(self.process.process, 0) == 0:
                    raise AssertionError(f"{keys!r}: expected {expected!r}, got {text[-750:]!r}")
                self.updated.wait(min(remaining, 0.2))

    def quit(self):
        self.step("q")
        if wait(self.process.process, 10000) != 0:
            raise AssertionError("q did not close the application")
        code = w.DWORD()
        checked(get_code(self.process.process, c.byref(code)))
        if code.value != 0:
            trace = ANSI.sub(b"", self.data).decode("utf-8", "replace")
            raise AssertionError(f"application exited with {code.value}: {trace[-500:]!r}")


@contextmanager
def conpty(exe, *args):
    with ExitStack() as resources:
        input_read, writer = os.pipe()
        reader, output_write = os.pipe()
        resources.callback(os.close, writer)
        resources.callback(os.close, reader)
        pty = w.HANDLE()
        try:
            # COORD is passed by value as a pair of 16-bit integers.
            hr = create_pty(120 | (32 << 16), msvcrt.get_osfhandle(input_read),
                            msvcrt.get_osfhandle(output_write), 0, c.byref(pty))
            if hr < 0:
                raise OSError(f"CreatePseudoConsole failed with HRESULT {hr & 0xffffffff:#x}")
        finally:
            os.close(input_read)
            os.close(output_write)

        session = Session(writer, reader)
        pump = threading.Thread(target=session.drain, daemon=True)
        pump.start()
        resources.callback(pump.join, 5)
        resources.callback(close_pty, pty)
        size = c.c_size_t()
        init_attrs(None, 1, 0, c.byref(size))
        attributes = c.create_string_buffer(size.value)
        checked(init_attrs(attributes, 1, 0, c.byref(size)))
        resources.callback(delete_attrs, attributes)
        checked(set_attr(attributes, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, pty,
                         c.sizeof(w.HANDLE), None, None))
        startup = StartupInfoEx()
        startup.cb, startup.attributes = c.sizeof(startup), c.addressof(attributes)
        launch = [sys.executable, "-I", "-X", "utf8", Path(__file__).resolve(), "--observe-mode",
                  exe, *args]
        cmd = c.create_unicode_buffer(subprocess.list2cmdline(launch))
        # An automated runner may have redirected standard streams to pipes. With null
        # handles Windows initializes the child's streams from its own pseudo console.
        with ExitStack() as restore:
            for handle in (-10, -11, -12):
                restore.callback(set_std, handle, get_std(handle))
                checked(set_std(handle, None))
            checked(create_process(sys.executable, cmd, None, None, False, EXTENDED_STARTUPINFO_PRESENT,
                                   None, str(exe.parent), c.byref(startup), c.byref(session.process)))
        close_handle(session.process.thread)
        process = session.process.process
        resources.callback(close_handle, process)
        try:
            yield session
            session.quit()
        finally:
            if wait(process, 0) != 0:
                terminate(process, 1)
                wait(process, 5000)
    data = session.data
    for enter, leave in [(b"\x1b[?1049h", b"\x1b[?1049l"), (b"\x1b[?25l", b"\x1b[?25h")]:
        if enter not in data or data.rfind(leave) <= data.rfind(enter):
            raise AssertionError(f"screen/cursor not restored: {data[-300:]!r}")


def smoke(source):
    target = Path(__file__).resolve().parents[1] / "target"
    with tempfile.TemporaryDirectory(prefix="smoke ", dir=target) as temp:
        folder = Path(temp)
        exe = folder / "pku-tui.exe"
        shutil.copyfile(source, exe)
        config = folder / "未初始化.toml"
        cache = folder / "缓存"
        cache.mkdir()
        sample = cache / "with_cache-1a"
        sample.write_bytes(bytes(1310720))
        # Confine even fallback paths to the disposable workspace, including preferences.
        os.environ.update(APPDATA=temp, LOCALAPPDATA=temp, PKU3B_CONFIG=str(config),
                          PKU3B_CACHE_DIR=str(folder / "fallback"))
        args = ["--config", config, "--cache-dir", cache]
        with conpty(exe, "--demo", *args) as demo:
            demo.step("", "本周答疑时间调整")
            demo.step(":", "命令面板")
            demo.step("pku3b a ls -a\r", "进程调度实验", "已评分", "92 / 100")
            demo.step("j", "下载本人提交", "已评分")
            demo.step("\x10", "命令面板")
            demo.step("a ls --help\r", "命令用法", "--all")
            demo.step("\x1b", "命令面板")
            demo.step("\x1b", "进程调度实验")
            demo.step("0", "加入用户 PATH", "课程学期")
            demo.step("3", "课程大纲", "下载全部附件")
            demo.step("jj", "将下载全部 2 个文件", "课后练习.docx")
            demo.step("a", "切换", "Enter", "下载")
            demo.step("j\r", "演示完成", "课后练习.docx")
            demo.step("\x1b", "详情")
            demo.step("d", "演示完成", "已下载")
            demo.step("j", "保存正文")
            demo.step(" ", "演示完成", "已保存")
        print("PASS  demo, : and Ctrl+P, grades, content downloads, --help, settings, terminal restore")
        with conpty(exe, *args) as local:
            local.step("", "初始化配置")
            local.step("\x1b", "命令")
            local.step(":", "命令面板")
            local.step("cache show\r", "确认执行")
            local.step("\r", "可清理缓存", "1.25 MiB", "按 Enter 返回")
            local.step("\r", "命令已完成")
        if config.exists() or sample.stat().st_size != 1310720:
            raise AssertionError("read-only command changed configuration or cache")
        print("PASS  isolated first launch, cache show, command return, terminal restore")


if __name__ == "__main__":
    if sys.argv[1] == "--observe-mode":
        sys.exit(observe_mode(sys.argv[2:]))
    smoke(Path(sys.argv[1]).resolve(strict=True))
