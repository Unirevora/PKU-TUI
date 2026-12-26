use bytes::Bytes;
use image::GenericImageView;
use lopdf::{
    Document, Object, Stream,
    content::{Content, Operation},
    dictionary,
};
use std::path::Path;

pub fn images2pdf(images: &[Bytes], dest: impl AsRef<Path>) -> anyhow::Result<()> {
    let mut doc = Document::with_version("1.5");

    let pages_id = doc.new_object_id();
    let mut page_ids = Vec::new();

    let mut readable = 0;
    let mut body_readable = false;
    for (index, bytes) in images.iter().enumerate() {
        let img = image::load_from_memory(bytes.as_ref())
            .map_err(|e| anyhow::anyhow!("第 {} 页无法解码：{e}", index + 1))?;
        let color_space = if img.color().channel_count() == 1 {
            "DeviceGray"
        } else {
            "DeviceRGB"
        };
        // Allow individual blank leaves, but reject an empty document or a cover alone.
        if img
            .as_bytes()
            .iter()
            .filter(|v| **v < 190)
            .take(128)
            .count()
            == 128
        {
            readable += 1;
            body_readable |= index >= images.len() / 5 && index < images.len() - images.len() / 5;
        }
        let (width, height) = img.dimensions();

        let image_id = doc.new_object_id();

        let image_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => width as i64,
                "Height" => height as i64,
                "ColorSpace" => color_space,
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode" // JPEG
            },
            bytes.to_vec(),
        );

        doc.objects.insert(image_id, Object::Stream(image_stream));

        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        width.into(),
                        0.into(),
                        0.into(),
                        height.into(),
                        0.into(),
                        0.into(),
                    ],
                ),
                Operation::new("Do", vec![Object::Name(b"Im0".to_vec())]),
                Operation::new("Q", vec![]),
            ],
        };

        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode()?));

        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! {
                "Im0" => image_id
            }
        });

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(),0.into(),width.into(),height.into()],
            "Contents" => content_id,
            "Resources" => resources_id
        });

        page_ids.push(page_id);
    }

    anyhow::ensure!(
        body_readable && (images.len() < 4 || readable > 1),
        "未检测到有效正文，未保存 PDF"
    );
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids
                .iter()
                .copied()
                .map(Object::Reference)
                .collect::<Vec<_>>(),
            "Count" => page_ids.len() as i64
        }),
    );

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id
    });

    doc.trailer.set("Root", catalog_id);

    doc.compress();
    doc.save(dest)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blank_body_is_rejected_before_writing() {
        let make = |color: u8| {
            let mut encoded = Vec::new();
            image::codecs::jpeg::JpegEncoder::new(&mut encoded)
                .encode(&vec![color; 32 * 32], 32, 32, image::ExtendedColorType::L8)
                .unwrap();
            Bytes::from(encoded)
        };
        let (cover, blank) = (make(0), make(255));
        let pages = [
            cover.clone(),
            blank.clone(),
            blank.clone(),
            blank.clone(),
            cover,
        ];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.pdf");
        let err = images2pdf(&pages, &path).unwrap_err();
        assert!(err.to_string().contains("有效正文"));
        assert!(!path.exists());
    }
}
