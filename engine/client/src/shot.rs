//! Screenshots, as PNG files.

use std::fs::File;
use std::io::{BufWriter, ErrorKind};
use std::path::Path;

use frost_assets::Image;

pub fn save(file: &Path, image: &Image) -> Result<(), String> {
    let out = File::create(file).map_err(|e| format!("{}: {e}", file.display()))?;
    write(out, image)
}

fn write(out: File, image: &Image) -> Result<(), String> {
    let mut encoder = png::Encoder::new(BufWriter::new(out), image.width as u32, image.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(image.rgba.as_flattened()).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}

/// Saves it under the time, as Minecraft does, and never over another one. Gives the name.
pub fn keep(folder: &Path, image: &Image) -> Result<String, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let [year, month, day, hour, minute, second] = crate::system::now();
    let time = format!("{year}-{month:02}-{day:02}_{hour:02}.{minute:02}.{second:02}");
    for number in 0.. {
        let name = if number == 0 { format!("{time}.png") } else { format!("{time}_{number}.png") };
        match File::create_new(folder.join(&name)) {
            Ok(out) => return write(out, image).map(|()| name),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", folder.join(name).display())),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_in_one_second_are_both_kept() {
        let folder = std::env::temp_dir().join(format!("frost-shot-{}", std::process::id()));
        let image = Image { width: 1, height: 2, rgba: vec![[1, 2, 3, 255], [4, 5, 6, 255]] };
        let names = [keep(&folder, &image).unwrap(), keep(&folder, &image).unwrap()];
        assert_ne!(names[0], names[1]);
        for name in names {
            let mut reader =
                png::Decoder::new(std::io::BufReader::new(File::open(folder.join(name)).unwrap())).read_info().unwrap();
            let mut data = [0; 8];
            reader.next_frame(&mut data).unwrap();
            assert_eq!(data, [1, 2, 3, 255, 4, 5, 6, 255]);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
