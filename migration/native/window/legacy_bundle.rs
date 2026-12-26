//! Build as an example in a disposable archive of the pinned Tauri source.
//! Both databases are in memory; no desktop configuration or helper is opened.
use prompthub_lib::{
    services::{
        folder::{self, CreateFolderInput},
        portable::{export_bundle, import_bundle, preview_bundle, ImportConflictPolicy},
        prompt::{self, PromptCreate},
    },
    storage::{create_memory_pool, init_schema},
};
use std::{env, fs, path::PathBuf};

const IMAGE: &[u8] = include_bytes!("../icons/32x32.png");
const TITLE: &str = "往返 · Café";
const BODY: &str = "東京 — mañana";
const FILE: &str = "fixture.png";

fn main() {
    let mut args = env::args_os().skip(1);
    let mode = args.next().expect("export or verify");
    let bundle = PathBuf::from(args.next().expect("isolated .prompthub path"));
    assert!(args.next().is_none() && bundle.is_absolute());
    let pool = create_memory_pool().unwrap();
    let conn = pool.get().unwrap();
    init_schema(&conn).unwrap();
    let root = tempfile::tempdir().unwrap();
    let media = root.path().join("media");
    if mode == "export" {
        assert!(!bundle.try_exists().unwrap());
        fs::create_dir(&media).unwrap();
        fs::write(media.join(FILE), IMAGE).unwrap();
        let mut parent_id = None;
        for name in ["Shelf", "資料"] {
            let input = CreateFolderInput {
                name: name.into(),
                parent_id,
                icon: None,
            };
            parent_id = Some(folder::create(&conn, input).unwrap().id);
        }
        prompt::create(
            &conn,
            PromptCreate {
                title: TITLE.into(),
                user_prompt: BODY.into(),
                folder_id: parent_id,
                images: Some(vec![FILE.into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let result = export_bundle(&conn, &media, &bundle).unwrap();
        assert_eq!(
            (result.prompts, result.revisions, result.media_files),
            (1, 1, 1)
        );
    } else {
        assert_eq!(mode, "verify");
        let preview = preview_bundle(&conn, &bundle).unwrap();
        assert_eq!(preview.format_version, 2);
        assert_eq!(
            (preview.additions, preview.conflicts, preview.folders),
            (1, 0, 2)
        );
        assert_eq!((preview.revisions, preview.media_files), (1, 1));
        assert!(prompt::list(&conn).unwrap().is_empty());
        let data = root.path().join("data");
        fs::create_dir(&data).unwrap();
        let result = import_bundle(
            &conn,
            &bundle,
            ImportConflictPolicy::Skip,
            &data,
            &root.path().join("backups"),
            &media,
            None,
        )
        .unwrap();
        assert_eq!(result.added, 1);
        let folders = folder::list(&conn).unwrap();
        let shelf = folders.iter().find(|f| f.name == "Shelf").unwrap();
        let child = folders.iter().find(|f| f.name == "資料").unwrap();
        assert_eq!(child.parent_id.as_ref(), Some(&shelf.id));
        let prompts = prompt::list(&conn).unwrap();
        assert_eq!(prompts.len(), 1);
        let row = &prompts[0];
        assert_eq!(row.title, TITLE);
        assert_eq!(row.user_prompt, BODY);
        assert_eq!(row.folder_id.as_ref(), Some(&child.id));
        assert_eq!(row.images, [FILE]);
        assert_eq!(row.current_version, 1);
        assert!([media.join(FILE), media.join("images").join(FILE)]
            .iter()
            .any(|p| fs::read(p).is_ok_and(|bytes| bytes == IMAGE)));
    }
    println!("Frozen bundle {mode:?}: v2, one Prompt, nested folders, v1 revision and PNG OK");
}
