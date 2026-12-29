use super::*;

#[test]
fn save_as_suggests_a_unique_copy_and_never_reuses_overwrite_confirmation() {
    let dir = std::env::temp_dir().join(format!("wl-copy-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let original = dir.join("升压 v1.2.wlproj");
    let copy = dir.join("升压 v1.2 - 副本.wlproj");
    let upper = dir.join("大写.WLPROJ");
    for p in [&original, &copy, &upper] {
        fs::write(p, []).unwrap();
    }
    crate::i18n::set(crate::i18n::Language::English);
    assert_eq!(
        Browser::new(SaveAs, Some(&original)).name,
        "升压 v1.2 - Copy.wlproj"
    );
    crate::i18n::set(crate::i18n::Language::Chinese);
    let mut save = Browser::new(SaveAs, Some(&original));
    assert_eq!(save.submit(), Some(dir.join("升压 v1.2 - 副本 2.wlproj")));
    crate::i18n::set(crate::i18n::Language::English);
    save.name = "版本 v1.3".into();
    assert_eq!(save.submit(), Some(dir.join("版本 v1.3.wlproj")));
    save.name = "升压 v1.2".into();
    assert_eq!(save.submit(), None);
    assert_eq!(save.confirm.as_ref(), Some(&original));
    save.name = "大写.WLPROJ".into();
    assert_eq!(save.submit(), None);
    assert_eq!(save.submit(), Some(upper.clone()));
    save.name = "测试/错误".into();
    assert_eq!(save.submit(), None);
    assert!(!save.err.is_empty() && save.confirm.is_none());
    for p in [original, copy, upper] {
        fs::remove_file(p).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn open_directory_selection_does_not_leak_between_folders() {
    let dir = std::env::temp_dir().join(format!("wl-open-test-{}", std::process::id()));
    let sub = dir.join("子目录");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(&sub).unwrap();
    let legacy = dir.join("旧设计.WLPROJ");
    let file = dir.join("LLC 1.2.wlproj");
    let other = sub.join("LLC 1.2.wlproj");
    let unrelated = dir.join("not_a_file_type_wlproj");
    for path in [&legacy, &file, &other, &unrelated] {
        fs::write(path, []).unwrap();
    }
    let mut open = Browser::new(Open, Some(&file));
    assert_eq!(open.entries.len(), 3);
    assert!(open.entries[0].0);
    open.name = "旧设计.WLPROJ".into();
    assert_eq!(open.submit(), Some(legacy.clone()));
    open.name = "LLC 1.2".into();
    assert_eq!(open.submit(), Some(file.clone()));
    open.enter(sub.clone());
    assert!(open.name.is_empty());
    assert_eq!(open.submit(), None);
    open.name = "错误工程".into();
    assert_eq!(open.submit(), None);
    assert!(open.err.contains("找不到"));
    open.directory_edited();
    assert!(open.name.is_empty() && open.entries.is_empty() && open.err.is_empty());
    for path in [legacy, file, other, unrelated] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(sub).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn compact_wizard_keeps_creation_controls_visible_and_drafts_separate() {
    use crate::i18n::{self, Language};
    use std::time::{Duration, Instant};
    let saved = i18n::current();
    for language in [Language::English, Language::Chinese] {
        i18n::set(language);
        let ctx = Context::default();
        setup(&ctx);
        // At 16 px, 960 x 630 leaves about 840 x 551 logical points.
        typography(&ctx, 14);
        let icons = Icons::new(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(840., 551.));
        let mut browser = Browser::new(New, Some(&std::env::temp_dir().join("wizard.wlproj")));
        browser.guided = true;
        let start = Instant::now();
        for browse in [false, true] {
            browser.folders_visible = browse;
            let mut stable = 0;
            loop {
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        assert!(browser.show(ctx, &icons).is_none());
                    },
                );
                assert!(start.elapsed() < Duration::from_secs(15));
                if browser.wizard_busy() {
                    std::thread::sleep(Duration::from_millis(4));
                    continue;
                }
                stable += 1;
                if stable < 4 {
                    continue;
                }
                let mut expected = vec![
                    i18n::tr("DAB 设计向导"),
                    i18n::tr("取消"),
                    i18n::tr("创建工程"),
                ];
                if !browse {
                    expected.push(i18n::tr("采用建议匝数"));
                }
                for shape in out.shapes {
                    if let Shape::Text(t) = shape.shape {
                        let content = t.galley.text().trim();
                        if expected.iter().any(|s| s == content) {
                            let bounds = t.visual_bounding_rect();
                            assert!(
                                screen.contains_rect(bounds)
                                    && shape.clip_rect.contains_rect(bounds),
                                "{content} outside {bounds:?} {screen:?}"
                            );
                            expected.retain(|s| s != content);
                        }
                    }
                }
                assert!(expected.is_empty(), "{expected:?}");
                break;
            }
        }
        let guided = browser.initial_project(16).unwrap();
        assert!(guided.circuit.is_dab() && guided.overview);
        browser.guided = false;
        browser.template = Template::Buck;
        let quick = browser.initial_project(16).unwrap();
        assert_eq!(quick.circuit, Template::Buck.graph());
        browser.guided = true;
        assert_eq!(browser.initial_project(16).unwrap(), guided);
    }
    i18n::set(saved);
}
