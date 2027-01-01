//! Only package-owned PNGs and a fixed set of already-loaded menu icons.
use crate::icons::Icons;
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use macroquad::prelude::Texture2D;
use prpr::ext::SafeTexture;
use serde_json::Value;
use std::{collections::BTreeMap, io::Cursor};

enum Image {
    Pixels(RgbaImage),
    Uploaded(SafeTexture),
}

#[derive(Default)]
pub(crate) struct Images(BTreeMap<String, Image>);

impl Images {
    pub fn decode(assets: &Value) -> Result<Self> {
        if let Some(data) = assets.get("ui") {
            ensure!(data.is_object() && serde_json::to_vec(data)?.len() <= 16384, "assets.ui must be an object within 16 KiB");
        }
        let mut result = Self::default();
        let Some(images) = assets.get("uiImages") else { return Ok(result) };
        let images = images.as_object().context("uiImages must map image names to PNG Base64 strings")?;
        ensure!(images.len() <= 16, "uiImages supports at most 16 images");
        let mut pixels = 0;
        for (key, source) in images {
            ensure!(!key.is_empty() && key.len() <= 64 && !key.starts_with("icon:"), "Invalid uiImages name");
            let bytes = STANDARD
                .decode(source.as_str().context("PNG must be a Base64 string")?)
                .context("Invalid Base64")?;
            let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
            let mut limits = Limits::default();
            limits.max_image_width = Some(1024);
            limits.max_image_height = Some(1024);
            limits.max_alloc = Some(16 << 20);
            reader.limits(limits);
            let image = reader.decode().with_context(|| format!("Invalid or oversized PNG: {key}"))?.into_rgba8();
            pixels += image.width() * image.height();
            ensure!(pixels <= 1024 * 1024, "uiImages total pixels exceed 1048576");
            result.0.insert(key.clone(), Image::Pixels(image));
        }
        Ok(result)
    }

    pub fn texture(&mut self, name: &str, icons: Option<&Icons>) -> Option<Texture2D> {
        if let Some(name) = name.strip_prefix("icon:") {
            return Some(**icon(name)?(icons?));
        }
        if let Some(key) = name.strip_prefix("cover:").filter(|_| !self.0.contains_key(name)) {
            return super::library::texture(key);
        }
        if let Some(key) = name.strip_prefix("backdrop:").filter(|_| !self.0.contains_key(name)) {
            return super::library::backdrop(key);
        }
        self.owned_texture(name).map(|tex| *tex)
    }

    pub(super) fn owned_texture(&mut self, name: &str) -> Option<SafeTexture> {
        let image = self.0.get_mut(name)?;
        if let Image::Pixels(data) = image {
            let texture = Texture2D::from_rgba8(data.width() as u16, data.height() as u16, data.as_raw());
            *image = Image::Uploaded(texture.into());
        }
        match image {
            Image::Uploaded(texture) => Some(texture.clone()),
            Image::Pixels(_) => None,
        }
    }
}

pub(super) fn known(name: &str, menu: bool, images: &Value) -> bool {
    match name.strip_prefix("icon:") {
        Some(key) => menu && icon(key).is_some(),
        None => images.get(name).is_some(),
    }
}

fn icon(name: &str) -> Option<fn(&Icons) -> &SafeTexture> {
    macro_rules! icons {
        ($($key:ident),*) => {
            match name {
                $(stringify!($key) => Some(|i| &i.$key),)*
                _ => None,
            }
        };
    }
    icons!(
        icon,
        play,
        retry,
        medal,
        respack,
        msg,
        settings,
        back,
        lang,
        download,
        user,
        info,
        delete,
        menu,
        edit,
        ldb,
        close,
        search,
        order,
        filter,
        star,
        star_outline,
        heart,
        heart_outline,
        cloud_none,
        cloud_check,
        plus,
        select,
        export
    )
}
