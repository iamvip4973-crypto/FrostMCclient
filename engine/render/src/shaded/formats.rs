//! Names that packs use for what OpenGL knows by number.

/// Internal format, format and type of a buffer.
pub fn buffer(name: &str) -> Option<[u32; 3]> {
    let (letters, rest) = name.split_at(name.find(|c: char| c.is_ascii_digit()).unwrap_or(name.len()));
    let special = match name {
        "RGBA2" => Some(glow::RGBA8),
        "R3_G3_B2" | "RGB5_A1" => Some(glow::RGB8),
        "RGB10_A2" => Some(glow::RGB10_A2),
        "R11F_G11F_B10F" => Some(glow::R11F_G11F_B10F),
        // Nothing can be drawn into the real one.
        "RGB9_E5" => Some(glow::RGB16F),
        "RGBA" => Some(glow::RGBA8),
        _ => None,
    };
    if let Some(internal) = special {
        return Some([internal, glow::RGBA, glow::FLOAT]);
    }
    let whole = rest.ends_with('I');
    let internal = match (letters, rest) {
        ("R", "8") => glow::R8,
        ("RG", "8") => glow::RG8,
        ("RGB", "8") => glow::RGB8,
        ("RGBA", "8") => glow::RGBA8,
        ("R", "8_SNORM") => glow::R8_SNORM,
        ("RG", "8_SNORM") => glow::RG8_SNORM,
        ("RGB", "8_SNORM") => glow::RGB8_SNORM,
        ("RGBA", "8_SNORM") => glow::RGBA8_SNORM,
        ("R", "16") => glow::R16,
        ("RG", "16") => glow::RG16,
        ("RGB", "16") => glow::RGB16,
        ("RGBA", "16") => glow::RGBA16,
        ("R", "16_SNORM") => glow::R16_SNORM,
        ("RG", "16_SNORM") => glow::RG16_SNORM,
        ("RGB", "16_SNORM") => glow::RGB16_SNORM,
        ("RGBA", "16_SNORM") => glow::RGBA16_SNORM,
        ("R", "16F") => glow::R16F,
        ("RG", "16F") => glow::RG16F,
        ("RGB", "16F") => glow::RGB16F,
        ("RGBA", "16F") => glow::RGBA16F,
        ("R", "32F") => glow::R32F,
        ("RG", "32F") => glow::RG32F,
        ("RGB", "32F") => glow::RGB32F,
        ("RGBA", "32F") => glow::RGBA32F,
        ("R", "8I") => glow::R8I,
        ("RG", "8I") => glow::RG8I,
        ("RGB", "8I") => glow::RGB8I,
        ("RGBA", "8I") => glow::RGBA8I,
        ("R", "8UI") => glow::R8UI,
        ("RG", "8UI") => glow::RG8UI,
        ("RGB", "8UI") => glow::RGB8UI,
        ("RGBA", "8UI") => glow::RGBA8UI,
        ("R", "16I") => glow::R16I,
        ("RG", "16I") => glow::RG16I,
        ("RGB", "16I") => glow::RGB16I,
        ("RGBA", "16I") => glow::RGBA16I,
        ("R", "16UI") => glow::R16UI,
        ("RG", "16UI") => glow::RG16UI,
        ("RGB", "16UI") => glow::RGB16UI,
        ("RGBA", "16UI") => glow::RGBA16UI,
        ("R", "32I") => glow::R32I,
        ("RG", "32I") => glow::RG32I,
        ("RGB", "32I") => glow::RGB32I,
        ("RGBA", "32I") => glow::RGBA32I,
        ("R", "32UI") => glow::R32UI,
        ("RG", "32UI") => glow::RG32UI,
        ("RGB", "32UI") => glow::RGB32UI,
        ("RGBA", "32UI") => glow::RGBA32UI,
        _ => return None,
    };
    let kind = if rest.ends_with("UI") { glow::UNSIGNED_INT } else { glow::INT };
    Some(if whole { [internal, glow::RGBA_INTEGER, kind] } else { [internal, glow::RGBA, glow::FLOAT] })
}

/// How the pixels of a raw picture lie in its file: their format, type and size in bytes.
pub fn pixels(format: &str, kind: &str) -> Option<(u32, u32, usize)> {
    let (format, parts) = match format {
        "RED" => (glow::RED, 1),
        "RG" => (glow::RG, 2),
        "RGB" => (glow::RGB, 3),
        "BGR" => (glow::BGR, 3),
        "RGBA" => (glow::RGBA, 4),
        "BGRA" => (glow::BGRA, 4),
        "RED_INTEGER" => (glow::RED_INTEGER, 1),
        "RG_INTEGER" => (glow::RG_INTEGER, 2),
        "RGB_INTEGER" => (glow::RGB_INTEGER, 3),
        "RGBA_INTEGER" => (glow::RGBA_INTEGER, 4),
        _ => return None,
    };
    let (kind, bytes) = match kind {
        "BYTE" => (glow::BYTE, 1),
        "UNSIGNED_BYTE" => (glow::UNSIGNED_BYTE, 1),
        "SHORT" => (glow::SHORT, 2),
        "UNSIGNED_SHORT" => (glow::UNSIGNED_SHORT, 2),
        "HALF_FLOAT" => (glow::HALF_FLOAT, 2),
        "INT" => (glow::INT, 4),
        "UNSIGNED_INT" => (glow::UNSIGNED_INT, 4),
        "FLOAT" => (glow::FLOAT, 4),
        _ => return None,
    };
    Some((format, kind, parts * bytes))
}

pub fn factor(name: &str) -> Option<u32> {
    Some(match name {
        "ZERO" => glow::ZERO,
        "ONE" => glow::ONE,
        "SRC_COLOR" => glow::SRC_COLOR,
        "ONE_MINUS_SRC_COLOR" => glow::ONE_MINUS_SRC_COLOR,
        "DST_COLOR" => glow::DST_COLOR,
        "ONE_MINUS_DST_COLOR" => glow::ONE_MINUS_DST_COLOR,
        "SRC_ALPHA" => glow::SRC_ALPHA,
        "ONE_MINUS_SRC_ALPHA" => glow::ONE_MINUS_SRC_ALPHA,
        "DST_ALPHA" => glow::DST_ALPHA,
        "ONE_MINUS_DST_ALPHA" => glow::ONE_MINUS_DST_ALPHA,
        "SRC_ALPHA_SATURATE" => glow::SRC_ALPHA_SATURATE,
        _ => return None,
    })
}

pub fn comparison(name: &str) -> Option<u32> {
    Some(match name.trim_start_matches("GL_") {
        "NEVER" => glow::NEVER,
        "LESS" => glow::LESS,
        "EQUAL" => glow::EQUAL,
        "LEQUAL" => glow::LEQUAL,
        "GREATER" => glow::GREATER,
        "NOTEQUAL" => glow::NOTEQUAL,
        "GEQUAL" => glow::GEQUAL,
        "ALWAYS" => glow::ALWAYS,
        _ => return None,
    })
}

/// Number of a buffer by any of its names, as a picture to read from.
pub fn buffer_number(name: &str) -> Option<usize> {
    let old = ["gcolor", "gdepth", "gnormal", "composite", "gaux1", "gaux2", "gaux3", "gaux4"];
    let number = name.strip_prefix("colortex").or_else(|| name.strip_prefix("colorimg")).map(str::parse::<usize>);
    number.map_or_else(|| old.iter().position(|o| *o == name), Result::ok).filter(|n| *n < 16)
}
