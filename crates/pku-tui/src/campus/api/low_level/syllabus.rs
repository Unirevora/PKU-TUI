use super::*;

pub const OAUTH_REDIR: &str = "http://elective.pku.edu.cn:80/elective2008/ssoLogin.do";
pub const SSO_LOGIN: &str = "https://elective.pku.edu.cn/elective2008/ssoLogin.do";

pub const SHOW_RESULTS: &str = "https://elective.pku.edu.cn/elective2008/edu/pku/stu/elective/controller/electiveWork/showResults.do";
pub const HELP_CONTROLLER: &str = "https://elective.pku.edu.cn/elective2008/edu/pku/stu/elective/controller/help/HelpController.jpf";
pub const SUPPLEMENT: &str = "https://elective.pku.edu.cn/elective2008/edu/pku/stu/elective/controller/supplement/supplement.jsp";
pub const SUPPLY_CANCEL: &str = "https://elective.pku.edu.cn/elective2008/edu/pku/stu/elective/controller/supplement/SupplyCancel.do";
pub const DRAW_SERVLET: &str = "https://elective.pku.edu.cn/elective2008/DrawServlet";
pub const VALIDATE: &str = "https://elective.pku.edu.cn/elective2008/edu/pku/stu/elective/controller/supplement/validate.do";

fn syllabus_system_notice(body: &str) -> Option<String> {
    let dom = Html::parse_document(body);
    let title_selector = scraper::Selector::parse("title").ok()?;
    let title = dom
        .select(&title_selector)
        .next()?
        .text()
        .collect::<String>();
    let is_notice_title = title.trim().contains("系统提示");
    let message_selector = scraper::Selector::parse("td.black, .black, #msgTips").ok()?;
    let messages: Vec<String> = dom
        .select(&message_selector)
        .map(|element| element.text().collect::<String>())
        .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|text| !text.is_empty())
        .collect();
    if is_notice_title && !messages.is_empty() {
        let message = messages.join(" ");
        return Some(message.trim().trim_start_matches("提示:").trim().to_owned());
    }
    if body.contains("系统正在准备新一轮的选课") {
        return Some("系统正在准备新一轮的选课，具体选课时间请关注门户通知。".to_owned());
    }
    None
}

fn check_syllabus_notice(body: &str) -> anyhow::Result<()> {
    if body.contains("用户选课类别ERR") {
        anyhow::bail!("页面显示用户选课类别ERR");
    }
    let Some(notice) = syllabus_system_notice(body) else {
        return Ok(());
    };
    if notice.contains("系统正在准备新一轮的选课")
        || notice.contains("具体选课时间请关注门户通知")
        || notice.contains("不在选课时间")
        || notice.contains("选课时间已结束")
        || notice.contains("未到选课时间")
    {
        anyhow::bail!("当前不在选课时间：{notice}");
    }
    if notice.contains("无选课权限")
        || notice.contains("没有选课权限")
        || notice.contains("权限不足")
        || notice.contains("未授权")
    {
        anyhow::bail!("无选课权限：{notice}");
    }
    anyhow::bail!("选课网系统提示：{notice}");
}

fn extract_dual_sida(body: &str) -> Option<String> {
    let normalized = body.replace("&amp;", "&");
    let sida_regex = regex::Regex::new(r#"[?&]sida=([0-9a-fA-F]{32})(?:[^0-9a-fA-F]|$)"#).ok()?;
    if let Some(captures) = sida_regex.captures(&normalized) {
        return Some(captures.get(1)?.as_str().to_owned());
    }
    let dom = Html::parse_document(&normalized);
    let input_selector = scraper::Selector::parse(r#"input[name="sida"]"#).ok()?;
    for element in dom.select(&input_selector) {
        if let Some(value) = element.value().attr("value")
            && value.len() == 32
            && value.chars().all(|character| character.is_ascii_hexdigit())
        {
            return Some(value.to_owned());
        }
    }
    None
}

impl LowLevelClient {
    /// 使用 OAuth login 返回的 token 登录选课网。登录状态会记录在 client cookie 中，无需返回值.
    pub async fn sb_login(&self, username: &str, password: &str) -> anyhow::Result<()> {
        let token = self
            .iaaa_oauth_login("syllabus", username, password, "", OAUTH_REDIR)
            .await?;

        log::debug!("IAAA OAuth login succeeded");

        let mut rng = rand::rng();
        let _rand: f64 = rng.sample(rand::distr::Open01);
        let _rand = format!("{_rand:.20}");

        let res = self
            .http_client
            .get(SSO_LOGIN)?
            .query(&[("_rand", _rand.as_str()), ("token", &token)])?
            .send()
            .await?;

        log::trace!("Expection: redir to http url");
        if res.status() == http::StatusCode::OK {
            // Check for dual degree selection page
            let body = res.text().await?;
            check_syllabus_notice(&body)?;
            let res = Html::parse_document(body.as_str());
            let selector1 =
                scraper::Selector::parse("#div1").expect("Static CSS selector should parse");
            let selector2 =
                scraper::Selector::parse("#div2").expect("Static CSS selector should parse");

            fn get_div_content_by_selector(
                html: &Html,
                selector: &scraper::Selector,
            ) -> Option<String> {
                html.select(selector)
                    .next()
                    .map(|element_ref| element_ref.inner_html())
            }
            let text1 = get_div_content_by_selector(&res, &selector1).ok_or(anyhow::anyhow!(
                "选课网登录返回 HTTP 200，但缺少 #div1（预期登录重定向或双学位选择页）"
            ))?;
            let text2 = get_div_content_by_selector(&res, &selector2).ok_or(anyhow::anyhow!(
                "选课网登录返回 HTTP 200，但缺少 #div2（预期登录重定向或双学位选择页）"
            ))?;
            if text1 == "主 修" && text2 == "辅 双" {
                anyhow::bail!(
                    "major or minor degree unspecified. Use `pku-tui s -d major|minor` to specify."
                );
            } else {
                anyhow::bail!("选课网双学位选择页内容异常：#div1={text1:?}, #div2={text2:?}");
            }
        }

        let url = extract_redirect_url(&res)?;

        log::trace!("Expection: redir to https url");
        let res = self.get_by_uri(url).await?;

        let url = extract_redirect_url(&res)?;

        log::trace!("final redir");
        let res = self.get_by_uri(url).await?;
        anyhow::ensure!(res.status().is_success(), "error status {}", res.status());

        Ok(())
    }

    /// 使用 OAuth login 返回的 token 登录选课网。登录状态会记录在 client cookie 中，无需返回值.
    pub async fn sb_login_dual_degree(
        &self,
        username: &str,
        password: &str,
        dual_sttp: &str,
    ) -> anyhow::Result<()> {
        let token = self
            .iaaa_oauth_login("syllabus", username, password, "", OAUTH_REDIR)
            .await?;

        log::debug!("IAAA OAuth login succeeded");

        let mut rng = rand::rng();
        let _rand: f64 = rng.sample(rand::distr::Open01);
        let _rand = format!("{_rand:.20}");

        let res = self
            .http_client
            .get(SSO_LOGIN)?
            .query(&[("_rand", _rand.as_str()), ("token", &token)])?
            .send()
            .await?;
        anyhow::ensure!(res.status().is_success(), "error status {}", res.status());

        let body = res.text().await?;
        check_syllabus_notice(&body)?;
        let normalized = body.replace("&amp;", "&");
        anyhow::ensure!(
            normalized.contains("sttp"),
            "双学位选择页缺少 sttp 参数，可能页面已更新"
        );
        let sida = extract_dual_sida(&body)
            .context("双学位选择页未找到 sida，可能页面已更新或当前不可选课")?;
        anyhow::ensure!(sida.len() == 32, "invalid sida length");

        let mut res = self
            .http_client
            .get(SSO_LOGIN)?
            .query(&[("sida", sida.as_str()), ("sttp", dual_sttp)])?
            .send()
            .await?;

        // Server may return either a redirect chain or a direct 200 after dual-degree selection.
        while let Ok(url) = extract_redirect_url(&res) {
            log::debug!(
                "dual degree sso redirected to {}",
                crate::campus::http::log_url(url)
            );
            res = self.get_by_uri(url).await?;
        }

        anyhow::ensure!(res.status().is_success(), "error status {}", res.status());

        Ok(())
    }

    /// 查看选课结果页面
    pub async fn sb_resultspage(&self) -> anyhow::Result<Html> {
        let res = self
            .http_client
            .get(SHOW_RESULTS)?
            .header(http::header::REFERER, HELP_CONTROLLER)?
            .send()
            .await?;

        anyhow::ensure!(res.status().is_success(), "status not success");

        let rbody = res.text().await?;
        let dom = scraper::Html::parse_document(&rbody);
        Ok(dom)
    }

    /// 查看补退选首页
    pub async fn sb_supplycancelpage(&self, username: &str) -> anyhow::Result<Html> {
        let res = self
            .http_client
            .get(SUPPLY_CANCEL)?
            .query(&[("xh", username)])?
            .header(http::header::REFERER, HELP_CONTROLLER)?
            .header(http::header::CACHE_CONTROL, "max-age=0")?
            .send()
            .await?;

        anyhow::ensure!(res.status().is_success(), "status not success");

        let rbody = res.text().await?;
        let dom = scraper::Html::parse_document(&rbody);
        Ok(dom)
    }

    /// 查看补退选页面，page=0 表示第一页
    pub async fn sb_supplementpage(&self, username: &str, page: usize) -> anyhow::Result<Html> {
        let res = self
            .http_client
            .get(SUPPLEMENT)?
            .query(&[
                ("xh", username),
                ("netui_row", &format!("electableListGrid;{}", page * 20)),
            ])?
            .header(http::header::REFERER, SUPPLY_CANCEL)?
            .header(http::header::CACHE_CONTROL, "max-age=0")?
            .send()
            .await?;

        anyhow::ensure!(res.status().is_success(), "status not success");

        let rbody = res.text().await?;
        let dom = scraper::Html::parse_document(&rbody);
        Ok(dom)
    }

    /// 获取验证码图片内容 (JPEG 格式)
    pub async fn sb_draw_servlet(&self) -> anyhow::Result<bytes::Bytes> {
        let mut rng = rand::rng();
        let _rand: f64 = rng.sample(rand::distr::Open01);
        let _rand = format!("{_rand:.20}");

        let res = self
            .http_client
            .get(DRAW_SERVLET)?
            .query(&[("Rand", &_rand)])?
            .header(http::header::REFERER, SUPPLY_CANCEL)?
            .send()
            .await?;

        anyhow::ensure!(res.status().is_success(), "status not success");
        let ct = res
            .headers()
            .get(http::header::CONTENT_TYPE)
            .context("no Content-Type header")?;
        anyhow::ensure!(ct == "image/jpeg", "Content-Type not image/jpeg: {ct:?}");

        let bytes = res.bytes().await?;
        Ok(bytes)
    }

    /// 发送验证码，返回验证结果。2 表示成功，1 表示未填写，0 表示不正确
    pub async fn sb_send_validation(&self, username: &str, code: &str) -> anyhow::Result<i32> {
        let mut rng = rand::rng();
        let _rand: f64 = rng.sample(rand::distr::Open01);
        let _rand = format!("{_rand:.20}");

        let body = format!("xh={username}&validCode={code}");

        let res = self
            .http_client
            .post(VALIDATE)?
            .header(http::header::REFERER, SUPPLY_CANCEL)?
            .header(
                http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded; charset=UTF-8",
            )?
            .body(body)
            .send()
            .await?;

        anyhow::ensure!(res.status().is_success(), "status not success");

        #[derive(serde::Deserialize)]
        struct ResData {
            valid: String,
        }

        let content = res.text().await?;
        let res_data: ResData =
            serde_json::from_str(&content).context("fail to parse response json")?;
        Ok(res_data.valid.parse()?)
    }

    pub async fn sb_elect_by_url(&self, url: &str) -> anyhow::Result<Html> {
        let res = self
            .http_client
            .get(url)?
            .header(http::header::REFERER, SUPPLY_CANCEL)?
            .send()
            .await?;

        anyhow::ensure!(res.status().is_success(), "status not success");
        let rbody = res.text().await?;
        let dom = scraper::Html::parse_document(&rbody);
        Ok(dom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREPARATION_NOTICE_BODY: &str = r#"
        <html><head><title>系统提示</title></head><body>
        <table><tr><td class="black"><strong>提示:</strong>系统正在准备新一轮的选课，具体选课时间请关注门户通知。<br/></td></tr></table>
        </body></html>
    "#;

    const PERMISSION_NOTICE_BODY: &str = r#"
        <html><head><title>系统提示</title></head><body>
        <table><tr><td class="black"><strong>提示:</strong>无选课权限。<br/></td></tr></table>
        </body></html>
    "#;

    const DUAL_SELECTION_BODY: &str = r#"
        <html><head><title>选课类别</title></head><body>
        <div id="div1">主 修</div><div id="div2">辅 双</div>
        <a href="/elective2008/ssoLogin.do?sttp=bzx&amp;sida=0123456789abcdef0123456789abcdef">主修</a>
        </body></html>
    "#;

    #[test]
    fn check_syllabus_notice_reports_preparation_period() {
        let error = check_syllabus_notice(PREPARATION_NOTICE_BODY).unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("当前不在选课时间"));
        assert!(message.contains("系统正在准备新一轮的选课"));
        assert!(!message.contains("Is the page updated"));
    }

    #[test]
    fn check_syllabus_notice_reports_permission() {
        let error = check_syllabus_notice(PERMISSION_NOTICE_BODY).unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("无选课权限"));
    }

    #[test]
    fn check_syllabus_notice_ignores_dual_selection_page() {
        assert!(check_syllabus_notice(DUAL_SELECTION_BODY).is_ok());
    }

    #[test]
    fn extract_dual_sida_handles_html_entity_and_parameter_order() {
        let sida = extract_dual_sida(DUAL_SELECTION_BODY).unwrap();
        assert_eq!(sida, "0123456789abcdef0123456789abcdef");
    }

    #[test]
    fn extract_dual_sida_reads_form_input() {
        let body = r#"
            <html><body><form action="/elective2008/ssoLogin.do">
            <input name="sida" value="abcdef0123456789abcdef0123456789" />
            <input name="sttp" value="bzx" />
            </form></body></html>
        "#;
        let sida = extract_dual_sida(body).unwrap();
        assert_eq!(sida, "abcdef0123456789abcdef0123456789");
    }

    #[test]
    fn extract_dual_sida_rejects_missing_or_short_value() {
        assert!(extract_dual_sida(PREPARATION_NOTICE_BODY).is_none());
        let body = r#"<a href="/ssoLogin.do?sida=abc&sttp=bzx">x</a>"#;
        assert!(extract_dual_sida(body).is_none());
    }

    /// 需要设置 `PKU3B_TEST_USERNAME` / `PKU3B_TEST_PASSWORD` 并连接真实选课网，
    /// 用 `cargo test -- --ignored` 手动运行
    #[compio::test]
    #[ignore = "requires a real PKU account (PKU3B_TEST_USERNAME / PKU3B_TEST_PASSWORD)"]
    async fn test_sb_login() {
        env_logger::builder()
            .filter_module("selectors::matching", log::LevelFilter::Info)
            .filter_module("html5ever::tokenizer", log::LevelFilter::Info)
            .filter_module("html5ever::tree_builder", log::LevelFilter::Info)
            .init();

        let c = LowLevelClient::create().unwrap();
        let username = std::env::var("PKU3B_TEST_USERNAME").unwrap();
        let password = std::env::var("PKU3B_TEST_PASSWORD").unwrap();
        c.sb_login(&username, &password).await.unwrap();
    }
}
