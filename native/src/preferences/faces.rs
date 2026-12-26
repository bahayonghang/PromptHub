use prompthub_core::{commands::settings::settings_list_system_fonts, models::Settings};
use windows::{Win32::Graphics::DirectWrite::*, core::HSTRING};

use crate::design::font_family;

#[test]
fn installed_latin_and_cjk_faces_measure_at_each_windows_scale() -> windows::core::Result<()> {
    let installed = settings_list_system_fonts();
    assert!(installed.iter().any(|name| name == "Segoe UI"));
    let settings = Settings {
        interface_font_stack: Some(vec!["PromptHub Absent Family".into(), "Segoe UI".into()]),
        ..Default::default()
    };
    let list = font_family(&settings, "zh");
    // SAFETY: DirectWrite's system collection is read-only. COM handles and
    // UTF-16 buffers outlive each call, including all output parameters.
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut fonts = None;
        factory.GetSystemFontCollection(&mut fonts, false)?;
        let fonts = fonts.unwrap();
        for weight in [DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD] {
            for (glyph, expected) in [('A', "Segoe UI"), ('中', "Microsoft YaHei UI")] {
                let mut resolved = None;
                for family in nsh_core::font_families(&list) {
                    let nsh_core::FamilyName::Named(name) = family else {
                        continue;
                    };
                    let mut index = 0;
                    let mut exists = Default::default();
                    fonts.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists)?;
                    if !exists.as_bool() {
                        continue;
                    }
                    let font = fonts.GetFontFamily(index)?.GetFirstMatchingFont(
                        weight,
                        DWRITE_FONT_STRETCH_NORMAL,
                        DWRITE_FONT_STYLE_NORMAL,
                    )?;
                    if font.HasCharacter(glyph as u32)?.as_bool() {
                        resolved = Some((name, font.GetWeight()));
                        break;
                    }
                }
                let (name, face_weight) =
                    resolved.expect("Windows test host needs Latin and Simplified Chinese fonts");
                assert_eq!(name, expected);
                if glyph.is_ascii() {
                    assert_eq!(face_weight, weight);
                }
                let mut previous = 0.;
                for percent in [100, 125, 150, 200] {
                    let size = 14. * percent as f32 / 100.;
                    let format = factory.CreateTextFormat(
                        &HSTRING::from(name),
                        &fonts,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        &HSTRING::from("zh-CN"),
                    )?;
                    let layout = factory.CreateTextLayout(&[glyph as u16], &format, 512., 512.)?;
                    let mut metrics = DWRITE_TEXT_METRICS::default();
                    layout.GetMetrics(&mut metrics)?;
                    assert!(metrics.width > previous && metrics.height >= size);
                    assert_eq!(metrics.lineCount, 1);
                    previous = metrics.width;
                    println!(
                        "{percent}% {name}: requested {}, matched {}, {:.1} x {:.1} DIP",
                        weight.0, face_weight.0, metrics.width, metrics.height
                    );
                }
            }
        }
    }
    Ok(())
}
