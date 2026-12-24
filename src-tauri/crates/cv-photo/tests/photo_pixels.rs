use cv_photo::{
    Asset, Crop, Dimensions, PhotoMode, Rect, SourceKind, photo_metrics, verify_embedded_png,
};
use flate2::{Compression, write::ZlibEncoder};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};

fn dim(width: u32, height: u32) -> Dimensions {
    Dimensions { width, height }
}

fn chunk(output: &mut Vec<u8>, name: &[u8; 4], bytes: &[u8]) {
    output.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    output.extend_from_slice(name);
    output.extend_from_slice(bytes);
    let mut crc = crc32fast::Hasher::new();
    crc.update(name);
    crc.update(bytes);
    output.extend_from_slice(&crc.finalize().to_be_bytes());
}

fn tiff(orientation: u16) -> Vec<u8> {
    // Little-endian TIFF. IFD0 has exactly one inline SHORT, followed by no next IFD.
    let mut bytes = vec![
        b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0,
    ];
    bytes.extend_from_slice(&orientation.to_le_bytes());
    bytes.extend_from_slice(&[0; 6]);
    bytes
}

fn compress(rows: &[u8]) -> Vec<u8> {
    let mut writer = ZlibEncoder::new(Vec::new(), Compression::fast());
    writer.write_all(rows).unwrap();
    writer.finish().unwrap()
}

fn png_with_stream(
    size: Dimensions,
    color: u8,
    depth: u8,
    interlace: u8,
    ancillary: &[(&[u8; 4], &[u8])],
    compressed: &[u8],
) -> Vec<u8> {
    let mut output = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&size.width.to_be_bytes());
    header.extend_from_slice(&size.height.to_be_bytes());
    header.extend_from_slice(&[depth, color, 0, 0, interlace]);
    chunk(&mut output, b"IHDR", &header);
    for (name, bytes) in ancillary {
        chunk(&mut output, name, bytes);
    }
    chunk(&mut output, b"IDAT", compressed);
    chunk(&mut output, b"IEND", &[]);
    output
}

fn rgba_rows(size: Dimensions) -> Vec<u8> {
    let mut rows = Vec::new();
    for y in 0..size.height {
        rows.push(0);
        for x in 0..size.width {
            rows.extend_from_slice(&[x as u8, y as u8, 0, if x == 0 { 0 } else { 128 }]);
        }
    }
    rows
}

fn decode_rgb(png: &[u8]) -> (Dimensions, Vec<u8>) {
    // Read the produced pixels independently through the PNG library.
    let mut decoder = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
    let mut output = vec![0; decoder.output_buffer_size().unwrap()];
    let info = decoder.next_frame(&mut output).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    (
        dim(info.width, info.height),
        output[..info.buffer_size()].to_vec(),
    )
}

fn rgb_at(rgb: &[u8], size: Dimensions, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * size.width + x) * 3) as usize;
    rgb[start..start + 3].try_into().unwrap()
}

#[test]
fn all_orientations_apply_once_before_crop_and_alpha_flattens() {
    let size = dim(66, 64);
    let compressed = compress(&rgba_rows(size));
    // Destination coordinates of source (65, 2), independent of implementation.
    let witnesses = [
        (65, 2),
        (0, 2),
        (0, 61),
        (65, 61),
        (2, 65),
        (61, 65),
        (61, 0),
        (2, 0),
    ];
    for (index, (x, y)) in witnesses.into_iter().enumerate() {
        let orientation = (index + 1) as u16;
        let exif = tiff(orientation);
        let png = png_with_stream(size, 6, 8, 0, &[(b"eXIf", &exif)], &compressed);
        let asset = Asset::capture(&png).unwrap();
        let expected = if orientation >= 5 { dim(64, 66) } else { size };
        assert_eq!(asset.info().orientation, orientation as u8);
        assert_eq!(asset.info().source_kind, SourceKind::Png);
        assert_eq!(asset.info().oriented_dimensions, expected);
        assert_eq!(asset.info().source_dimensions, size);
        assert_eq!(asset.info().source_bytes, png.len());
        assert_eq!(
            asset.info().source_sha256,
            <[u8; 32]>::from(Sha256::digest(&png))
        );
        assert_eq!(rgb_at(asset.rgb(), expected, x, y), [160, 128, 127]);
        assert_eq!(
            asset.info().rgb_sha256,
            <[u8; 32]>::from(Sha256::digest(asset.rgb()))
        );
        let recovered = Asset::restore(asset.info().clone(), asset.rgb().to_vec()).unwrap();
        assert_eq!(recovered.rgb(), asset.rgb());
        assert_eq!(
            recovered.centered_crop(),
            if orientation >= 5 {
                Crop {
                    x: 0,
                    y: 1,
                    side: 64,
                }
            } else {
                Crop {
                    x: 1,
                    y: 0,
                    side: 64,
                }
            }
        );
    }
}

#[test]
fn source_metadata_never_leaves_normalized_preview_or_embedded_png() {
    let size = dim(65, 64);
    let compressed = compress(&rgba_rows(size));
    let png = png_with_stream(
        size,
        6,
        8,
        0,
        &[
            (b"tEXt", b"Camera\x00Synthetic camera and location"),
            (b"zTXt", b"Location\x00\x00deliberately not inflated"),
        ],
        &compressed,
    );
    let asset = Asset::capture(&png).unwrap();
    for rendered in [
        asset
            .preview(PhotoMode::Fit, asset.centered_crop())
            .unwrap(),
        asset.render(PhotoMode::Fit, asset.centered_crop()).unwrap(),
    ] {
        assert_eq!(rendered.png_dimensions, size);
        let (_, rgb) = decode_rgb(&rendered.png);
        assert_eq!(rgb, asset.rgb());
        assert_eq!(rgb_at(&rgb, size, 0, 0), [255, 255, 255]);
        assert!(!rendered.png.windows(6).any(|window| window == b"Camera"));
        assert!(!rendered.png.windows(8).any(|window| window == b"Location"));
        verify_embedded_png(&rendered.png, size, rendered.png_rgb_sha256).unwrap();
    }
    assert!(verify_embedded_png(&png, size, asset.info().rgb_sha256).is_err());
}

#[test]
fn source_admission_rejects_bad_dimensions_orientation_chunks_and_expansion() {
    let size = dim(64, 64);
    let good_rows = rgba_rows(size);
    let good_stream = compress(&good_rows);
    let identity = tiff(1);
    let bad_value = tiff(9);
    let mut duplicate_tag = identity.clone();
    duplicate_tag[8] = 2;
    duplicate_tag.splice(22..22, identity[10..22].iter().copied());
    let too_large = vec![0; 64 * 1024 + 1];
    let oversized_skipped = vec![0; 256 * 1024 + 1];
    for ancillary in [
        vec![
            (b"eXIf", identity.as_slice()),
            (b"eXIf", identity.as_slice()),
        ],
        vec![(b"eXIf", bad_value.as_slice())],
        vec![(b"eXIf", duplicate_tag.as_slice())],
        vec![(b"eXIf", &[b'I', b'I'][..])],
        vec![(b"eXIf", too_large.as_slice())],
        vec![(b"tEXt", oversized_skipped.as_slice())],
        vec![(b"acTL", &[0; 8][..])],
    ] {
        assert!(Asset::capture(&png_with_stream(size, 6, 8, 0, &ancillary, &good_stream)).is_err());
    }
    for (size, interlace, stream) in [
        (dim(63, 64), 0, good_stream.clone()),
        (dim(4097, 64), 0, good_stream.clone()),
        (size, 1, good_stream.clone()),
        (size, 0, compress(&good_rows[..good_rows.len() - 1])),
        (size, 0, compress(&[good_rows.as_slice(), &[0]].concat())),
        (
            size,
            0,
            [good_stream.as_slice(), good_stream.as_slice()].concat(),
        ),
        (size, 0, good_stream[..good_stream.len() - 4].to_vec()),
    ] {
        assert!(Asset::capture(&png_with_stream(size, 6, 8, interlace, &[], &stream)).is_err());
    }
    let mut extra = png_with_stream(size, 6, 8, 0, &[], &good_stream);
    extra.push(0);
    assert!(Asset::capture(&extra).is_err());
    let mut wrong_crc = png_with_stream(size, 6, 8, 0, &[], &good_stream);
    wrong_crc[29] ^= 1;
    assert!(Asset::capture(&wrong_crc).is_err());
}

fn jpeg_segment(bytes: &mut Vec<u8>, marker: u8, payload: &[u8]) {
    bytes.extend_from_slice(&[0xff, marker]);
    bytes.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    bytes.extend_from_slice(payload);
}

fn grayscale_jpeg(progressive: bool, exif: Option<&[u8]>) -> Vec<u8> {
    // One 64 × 64 grayscale frame, 64 blocks, all DC/AC coefficients zero.
    // The only DC and AC Huffman symbols each have code 0 of length one.
    let mut jpeg = vec![0xff, 0xd8];
    if let Some(exif) = exif {
        jpeg_segment(&mut jpeg, 0xe1, &[b"Exif\0\0".as_slice(), exif].concat());
    }
    let mut quant = vec![0];
    quant.extend_from_slice(&[1; 64]);
    jpeg_segment(&mut jpeg, 0xdb, &quant);
    jpeg_segment(
        &mut jpeg,
        if progressive { 0xc2 } else { 0xc0 },
        &[8, 0, 64, 0, 64, 1, 1, 0x11, 0],
    );
    for table in [0, 0x10] {
        let mut huffman = vec![table, 1];
        huffman.extend_from_slice(&[0; 16]);
        jpeg_segment(&mut jpeg, 0xc4, &huffman);
    }
    jpeg_segment(
        &mut jpeg,
        0xda,
        &[1, 1, 0, 0, if progressive { 0 } else { 63 }, 0],
    );
    jpeg.extend_from_slice(&vec![0; if progressive { 8 } else { 16 }]);
    if progressive {
        jpeg_segment(&mut jpeg, 0xda, &[1, 1, 0, 1, 63, 0]);
        jpeg.extend_from_slice(&[0; 8]);
    }
    jpeg.extend_from_slice(&[0xff, 0xd9]);
    jpeg
}

#[test]
fn baseline_and_progressive_jpeg_decode_and_refuse_truncated_entropy_or_extra_stream() {
    for progressive in [false, true] {
        let jpeg = grayscale_jpeg(progressive, Some(&tiff(8)));
        let asset = Asset::capture(&jpeg).unwrap();
        assert_eq!(asset.info().source_kind, SourceKind::Jpeg);
        assert_eq!(asset.info().orientation, 8);
        assert_eq!(asset.info().oriented_dimensions, dim(64, 64));
        assert!(asset.rgb().iter().all(|&sample| sample == 128));
        let mut incomplete = jpeg.clone();
        incomplete.remove(incomplete.len() - 3);
        assert!(Asset::capture(&incomplete).is_err());
        let mut extra = jpeg.clone();
        extra.extend_from_slice(&jpeg);
        assert!(Asset::capture(&extra).is_err());
        let mut bad = jpeg.clone();
        bad[4] = 0xff; // APP1 length contradicts the actual bytes.
        assert!(Asset::capture(&bad).is_err());
    }
}

#[test]
fn exact_fractional_overlap_mixed_cells_fitted_raster_and_print_metrics() {
    let size = dim(1201, 64);
    let mut rows = Vec::new();
    for y in 0..size.height {
        rows.push(0);
        for x in 0..size.width {
            let value = if x == 0 && y == 0 { 0 } else { 255 };
            rows.extend_from_slice(&[value, 128, 255 - value]);
        }
    }
    let asset = Asset::capture(&png_with_stream(size, 2, 8, 0, &[], &compress(&rows))).unwrap();
    let crop = Crop {
        x: 10,
        y: 0,
        side: 64,
    };
    let fit = asset.render(PhotoMode::Fit, crop).unwrap();
    assert_eq!(
        fit.metrics.source_rect,
        Rect {
            x: 0,
            y: 0,
            width: 1201,
            height: 64
        }
    );
    assert_eq!(fit.metrics.embedded_dimensions, dim(1200, 64));
    assert_eq!(
        (fit.metrics.width_emu, fit.metrics.height_emu),
        (1_152_000, 61_389)
    );
    assert!(!fit.metrics.low_resolution);
    assert_eq!(
        fit.metrics,
        photo_metrics(size, PhotoMode::Fit, crop).unwrap()
    );
    let (rendered_size, pixels) = decode_rgb(&fit.png);
    assert_eq!(rendered_size, dim(1200, 64));
    assert_eq!(rgb_at(&pixels, rendered_size, 0, 0), [0, 128, 255]);
    assert_eq!(rgb_at(&pixels, rendered_size, 1, 0), [255, 128, 0]);
    let cropped = asset.render(PhotoMode::Crop, crop).unwrap();
    assert_eq!(
        cropped.metrics.source_rect,
        Rect {
            x: 10,
            y: 0,
            width: 64,
            height: 64
        }
    );
    assert_eq!(cropped.metrics.embedded_dimensions, dim(64, 64));
    assert_eq!(
        (cropped.metrics.width_emu, cropped.metrics.height_emu),
        (1_152_000, 1_152_000)
    );
    assert!(cropped.metrics.low_resolution);
    assert!((cropped.metrics.ppi_x() - 50.8).abs() < 0.00001);
    let preview = asset.preview(PhotoMode::Fit, crop).unwrap();
    assert_eq!(preview.metrics, fit.metrics);
    assert_eq!(preview.png_dimensions, dim(512, 27));
    verify_embedded_png(&fit.png, rendered_size, fit.png_rgb_sha256).unwrap();
    assert!(verify_embedded_png(&fit.png, dim(1200, 63), fit.png_rgb_sha256).is_err());
    assert!(verify_embedded_png(&fit.png, rendered_size, [0; 32]).is_err());
}

#[test]
fn mixed_cells_round_once_and_crop_memory_is_valid_even_in_fit() {
    let size = dim(64, 64);
    let source = vec![0; 64 * (1 + 64 * 3)];
    let asset = Asset::capture(&png_with_stream(size, 2, 8, 0, &[], &compress(&source))).unwrap();
    let invalid = Crop {
        x: 1,
        y: 0,
        side: 64,
    };
    assert!(asset.render(PhotoMode::Fit, invalid).is_err());
    assert!(asset.render(PhotoMode::Crop, invalid).is_err());
    let mut info = asset.info().clone();
    info.rgb_sha256[0] ^= 1;
    assert!(Asset::restore(info, asset.rgb().to_vec()).is_err());
    let mut info = asset.info().clone();
    info.source_dimensions = dim(65, 64);
    assert!(Asset::restore(info, asset.rgb().to_vec()).is_err());

    // Each 2 × 2 checkerboard cell spans a perfect half of the 512 × 512 raster.
    let size = dim(1024, 1024);
    let mut rows = Vec::new();
    for y in 0..size.height {
        rows.push(0);
        for x in 0..size.width {
            let selected = (x + y).is_multiple_of(2);
            rows.extend_from_slice(if selected { &[1, 5, 0] } else { &[0, 0, 255] });
        }
    }
    let large = Asset::capture(&png_with_stream(size, 2, 8, 0, &[], &compress(&rows))).unwrap();
    let preview = large
        .preview(PhotoMode::Fit, large.centered_crop())
        .unwrap();
    let (dimensions, pixels) = decode_rgb(&preview.png);
    assert_eq!(dimensions, dim(512, 512));
    assert!(pixels.chunks_exact(3).all(|pixel| pixel == [1, 3, 128]));
}

#[test]
fn png_indexed_transparency_and_full_precision_alpha_are_checked_before_mapping() {
    let size = dim(64, 64);
    let mut packed = Vec::new();
    for _ in 0..size.height {
        packed.push(0);
        packed.extend_from_slice(&[0x11; 16]); // Four 2-bit pixels: 0, 1, 0, 1.
    }
    let palette = [0, 128, 255, 255, 128, 0];
    let opacity = [128, 0];
    let png = png_with_stream(
        size,
        3,
        2,
        0,
        &[(b"PLTE", &palette), (b"tRNS", &opacity)],
        &compress(&packed),
    );
    let asset = Asset::capture(&png).unwrap();
    assert_eq!(rgb_at(asset.rgb(), size, 0, 0), [127, 191, 255]);
    assert_eq!(rgb_at(asset.rgb(), size, 1, 0), [255, 255, 255]);
    assert!(
        Asset::capture(&png_with_stream(
            size,
            3,
            2,
            0,
            &[(b"PLTE", &palette), (b"tRNS", &[0, 0, 0])],
            &compress(&packed)
        ))
        .is_err()
    );
    packed[1] = 0x80; // The first sample is palette index two, which is absent.
    assert!(
        Asset::capture(&png_with_stream(
            size,
            3,
            2,
            0,
            &[(b"PLTE", &palette)],
            &compress(&packed)
        ))
        .is_err()
    );

    let pixel = [0u16, 65535, 32768, 32768].map(u16::to_be_bytes);
    let mut row = vec![0];
    row.extend_from_slice(&pixel.as_flattened().repeat(size.width as usize));
    let rows = row.repeat(size.height as usize);
    let png = png_with_stream(size, 6, 16, 0, &[], &compress(&rows));
    let asset = Asset::capture(&png).unwrap();
    assert!(
        asset
            .rgb()
            .chunks_exact(3)
            .all(|pixel| pixel == [127, 255, 191])
    );
    let grayscale = vec![0; 64 * (1 + 64 / 8)];
    let png = png_with_stream(size, 0, 1, 0, &[(b"tRNS", &[0, 2])], &compress(&grayscale));
    assert!(Asset::capture(&png).is_err());
}

struct JpegBits {
    bytes: Vec<u8>,
    current: u8,
    used: u8,
}

impl JpegBits {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            current: 0,
            used: 0,
        }
    }

    fn write(&mut self, value: u8, bits: u8) {
        for bit in (0..bits).rev() {
            self.current = (self.current << 1) | ((value >> bit) & 1);
            self.used += 1;
            if self.used == 8 {
                self.bytes.push(self.current);
                if self.current == 255 {
                    self.bytes.push(0);
                }
                self.current = 0;
                self.used = 0;
            }
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.used != 0 {
            let padding = 8 - self.used;
            self.write((1u8 << padding) - 1, padding);
        }
        self.bytes
    }
}

fn jpeg_frame(size: Dimensions, components: &[[u8; 3]], progressive: bool) -> Vec<u8> {
    let mut jpeg = vec![0xff, 0xd8];
    let mut quant = vec![0];
    quant.extend_from_slice(&[1; 64]);
    jpeg_segment(&mut jpeg, 0xdb, &quant);
    let mut header = vec![8];
    header.extend_from_slice(&(size.height as u16).to_be_bytes());
    header.extend_from_slice(&(size.width as u16).to_be_bytes());
    header.push(components.len() as u8);
    for component in components {
        header.extend_from_slice(component);
    }
    jpeg_segment(&mut jpeg, if progressive { 0xc2 } else { 0xc0 }, &header);
    jpeg
}

fn jpeg_huffman(jpeg: &mut Vec<u8>, table: u8, symbols: &[u8]) {
    // Canonical table with codes 0, 10, 110, ...; no all-ones symbol.
    let mut data = vec![table];
    data.extend((0..16).map(|index| u8::from(index < symbols.len())));
    data.extend_from_slice(symbols);
    jpeg_segment(jpeg, 0xc4, &data);
}

fn jpeg_scan(
    jpeg: &mut Vec<u8>,
    components: &[u8],
    first: u8,
    last: u8,
    approximation: u8,
    entropy: Vec<u8>,
) {
    let mut header = vec![components.len() as u8];
    for id in components {
        header.extend_from_slice(&[*id, 0]);
    }
    header.extend_from_slice(&[first, last, approximation]);
    jpeg_segment(jpeg, 0xda, &header);
    jpeg.extend_from_slice(&entropy);
}

fn zero_bits(count: usize) -> Vec<u8> {
    let mut bits = JpegBits::new();
    for _ in 0..count {
        bits.write(0, 1);
    }
    bits.finish()
}

#[test]
fn progressive_refinement_reconstructs_the_same_nonzero_coefficients_as_baseline() {
    let size = dim(64, 64);
    let make = |progressive| {
        let mut jpeg = jpeg_frame(size, &[[1, 0x11, 0]], progressive);
        jpeg_huffman(&mut jpeg, 0, &[0, 3, 4]); // DC differences are 0, 4, or 8.
        jpeg_huffman(&mut jpeg, 0x10, &[0, 1, 2]); // AC EOB, size 1, size 2.
        let mut entropy = JpegBits::new();
        if progressive {
            for index in 0..64 {
                if index == 0 {
                    entropy.write(0b10, 2);
                    entropy.write(0b100, 3);
                } else {
                    entropy.write(0, 1);
                }
            }
            jpeg_scan(&mut jpeg, &[1], 0, 0, 1, entropy.finish());
            let mut entropy = JpegBits::new();
            for _ in 0..64 {
                entropy.write(0b10, 2); // First AC coefficient = +1 at approximation one.
                entropy.write(1, 1);
                entropy.write(0, 1); // EOB.
            }
            jpeg_scan(&mut jpeg, &[1], 1, 63, 1, entropy.finish());
            jpeg_scan(&mut jpeg, &[1], 0, 0, 0x10, zero_bits(64));
            let mut entropy = JpegBits::new();
            for _ in 0..64 {
                entropy.write(0, 1); // EOB run of one block.
                entropy.write(1, 1); // Refine the previous AC value from 2 to 3.
            }
            jpeg_scan(&mut jpeg, &[1], 1, 63, 0x10, entropy.finish());
        } else {
            for index in 0..64 {
                if index == 0 {
                    entropy.write(0b110, 3);
                    entropy.write(0b1000, 4);
                } else {
                    entropy.write(0, 1);
                }
                entropy.write(0b110, 3); // AC = +3 in a sequential scan.
                entropy.write(0b11, 2);
                entropy.write(0, 1);
            }
            jpeg_scan(&mut jpeg, &[1], 0, 63, 0, entropy.finish());
        }
        jpeg.extend_from_slice(&[0xff, 0xd9]);
        jpeg
    };
    let baseline = Asset::capture(&make(false)).unwrap();
    let progressive = Asset::capture(&make(true)).unwrap();
    assert_eq!(baseline.rgb(), progressive.rgb());
    assert_ne!(
        rgb_at(baseline.rgb(), size, 0, 0),
        rgb_at(baseline.rgb(), size, 7, 0)
    );
    assert_eq!(
        rgb_at(baseline.rgb(), size, 0, 0),
        rgb_at(baseline.rgb(), size, 8, 0)
    );
}

#[test]
fn jpeg_subsampled_color_odd_edges_and_restart_intervals_have_complete_entropy() {
    let size = dim(129, 131); // Triggers the pinned decoder's worker threads.
    let components = [[1, 0x22, 0], [2, 0x11, 0], [3, 0x11, 0]];
    for progressive in [false, true] {
        let mut jpeg = jpeg_frame(size, &components, progressive);
        jpeg_huffman(&mut jpeg, 0, &[0]);
        jpeg_huffman(&mut jpeg, 0x10, &[0]);
        if progressive {
            jpeg_scan(&mut jpeg, &[1, 2, 3], 0, 0, 0, zero_bits(9 * 9 * 6));
            jpeg_scan(&mut jpeg, &[1], 1, 63, 0, zero_bits(17 * 17));
            jpeg_scan(&mut jpeg, &[2], 1, 63, 0, zero_bits(9 * 9));
            jpeg_scan(&mut jpeg, &[3], 1, 63, 0, zero_bits(9 * 9));
        } else {
            jpeg_scan(&mut jpeg, &[1, 2, 3], 0, 63, 0, zero_bits(9 * 9 * 6 * 2));
        }
        jpeg.extend_from_slice(&[0xff, 0xd9]);
        let asset = Asset::capture(&jpeg).unwrap();
        assert_eq!(asset.info().source_dimensions, size);
        assert!(asset.rgb().iter().all(|&sample| sample == 128));
    }
    let mut jpeg = jpeg_frame(dim(64, 64), &[[1, 0x11, 0]], false);
    jpeg_huffman(&mut jpeg, 0, &[0]);
    jpeg_huffman(&mut jpeg, 0x10, &[0]);
    jpeg_segment(&mut jpeg, 0xdd, &[0, 3]);
    let mut entropy = Vec::new();
    for interval in 0..21 {
        entropy.extend_from_slice(&zero_bits(6));
        entropy.extend_from_slice(&[0xff, 0xd0 + interval % 8]);
    }
    entropy.extend_from_slice(&zero_bits(2));
    jpeg_scan(&mut jpeg, &[1], 0, 63, 0, entropy);
    jpeg.extend_from_slice(&[0xff, 0xd9]);
    let asset = Asset::capture(&jpeg).unwrap();
    assert!(asset.rgb().iter().all(|&sample| sample == 128));
    let restart = jpeg
        .windows(2)
        .position(|bytes| bytes == [0xff, 0xd0])
        .unwrap();
    jpeg[restart + 1] = 0xd1;
    assert!(Asset::capture(&jpeg).is_err());
}

#[test]
fn jpeg_refuses_excess_scan_and_progressive_workspace_before_pixel_decode() {
    use cv_photo::PhotoError;
    let components = [[1, 0x11, 0], [2, 0x11, 0], [3, 0x11, 0]];
    let mut excessive = jpeg_frame(dim(4096, 4096), &components, true);
    excessive.extend_from_slice(&[0xff, 0xd9]);
    assert_eq!(Asset::capture(&excessive).unwrap_err(), PhotoError::Budget);

    let mut jpeg = jpeg_frame(dim(64, 64), &[[1, 0x11, 0]], true);
    jpeg_huffman(&mut jpeg, 0, &[0]);
    jpeg_huffman(&mut jpeg, 0x10, &[0]);
    jpeg_scan(&mut jpeg, &[1], 0, 0, 0, zero_bits(64));
    for coefficient in 1..=32 {
        jpeg_scan(&mut jpeg, &[1], coefficient, coefficient, 0, zero_bits(64));
    }
    jpeg.extend_from_slice(&[0xff, 0xd9]);
    assert_eq!(Asset::capture(&jpeg).unwrap_err(), PhotoError::Unsupported);
}

#[test]
fn long_boundary_source_quantizes_the_short_edge_without_padding() {
    let size = dim(4096, 64);
    let mut rows = Vec::new();
    for _ in 0..size.height {
        rows.push(0);
        rows.extend_from_slice(&vec![128; size.width as usize]);
    }
    let asset = Asset::capture(&png_with_stream(size, 0, 8, 0, &[], &compress(&rows))).unwrap();
    assert_eq!(asset.info().source_dimensions, size);
    let crop = asset.centered_crop();
    let embedded = asset.render(PhotoMode::Fit, crop).unwrap();
    assert_eq!(embedded.png_dimensions, dim(1200, 19));
    assert_eq!(
        (embedded.metrics.width_emu, embedded.metrics.height_emu),
        (1_152_000, 18_000)
    );
    let preview = asset.preview(PhotoMode::Fit, crop).unwrap();
    assert_eq!(preview.png_dimensions, dim(512, 8));
    verify_embedded_png(
        &embedded.png,
        embedded.png_dimensions,
        embedded.png_rgb_sha256,
    )
    .unwrap();
}

#[test]
fn embedded_verification_accepts_a_distinct_valid_zlib_encoding_of_the_same_pixels() {
    let size = dim(64, 64);
    let scan = [42u8, 17, 91].repeat(size.width as usize);
    let rgb = scan.repeat(size.height as usize);
    let mut row = vec![0];
    row.extend_from_slice(&scan);
    let rows = row.repeat(size.height as usize);
    let source = png_with_stream(size, 2, 8, 0, &[], &compress(&rows));
    let asset = Asset::capture(&source).unwrap();
    let rendered = asset.render(PhotoMode::Fit, asset.centered_crop()).unwrap();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::none());
    encoder.write_all(&rows).unwrap();
    let different = png_with_stream(size, 2, 8, 0, &[], &encoder.finish().unwrap());
    assert_ne!(different, rendered.png);
    let expected = <[u8; 32]>::from(Sha256::digest(&rgb));
    verify_embedded_png(&rendered.png, size, expected).unwrap();
    verify_embedded_png(&different, size, expected).unwrap();
}

#[test]
fn jpeg_rejects_out_of_range_dc_predictors_and_shifted_progressive_coefficients() {
    use cv_photo::PhotoError;
    let mut baseline = jpeg_frame(dim(64, 64), &[[1, 0x11, 0]], false);
    jpeg_huffman(&mut baseline, 0, &[0, 10]);
    jpeg_huffman(&mut baseline, 0x10, &[0]);
    let mut entropy = JpegBits::new();
    for index in 0..64 {
        if index < 2 {
            entropy.write(0b10, 2);
            entropy.write(0xff, 8);
            entropy.write(0b11, 2); // +1023; the second block would have DC 2046.
        } else {
            entropy.write(0, 1);
        }
        entropy.write(0, 1);
    }
    jpeg_scan(&mut baseline, &[1], 0, 63, 0, entropy.finish());
    baseline.extend_from_slice(&[0xff, 0xd9]);
    assert_eq!(
        Asset::capture(&baseline).unwrap_err(),
        PhotoError::Malformed
    );

    let mut progressive = jpeg_frame(dim(64, 64), &[[1, 0x11, 0]], true);
    jpeg_huffman(&mut progressive, 0, &[0]);
    jpeg_huffman(&mut progressive, 0x10, &[0, 10]);
    jpeg_scan(&mut progressive, &[1], 0, 0, 0, zero_bits(64));
    let mut entropy = JpegBits::new();
    for _ in 0..64 {
        entropy.write(0b10, 2);
        entropy.write(0xff, 8);
        entropy.write(0b11, 2); // AC = 1023 * 2, outside 8-bit JPEG coefficient bounds.
        entropy.write(0, 1);
    }
    jpeg_scan(&mut progressive, &[1], 1, 63, 1, entropy.finish());
    progressive.extend_from_slice(&[0xff, 0xd9]);
    assert_eq!(
        Asset::capture(&progressive).unwrap_err(),
        PhotoError::Malformed
    );
}
