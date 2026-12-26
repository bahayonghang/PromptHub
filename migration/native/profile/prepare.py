"""Prepare an unscored Windows diagnostic source export, never a timing reference."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile


HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from native_reference import reference

PIN = reference(HERE.parent)


def insert(text, anchor, addition, *, after=False):
    if text.count(anchor) != 1:
        raise ValueError(f'not a unique diagnostic boundary: {anchor}')
    return text.replace(anchor, anchor + addition if after else addition + anchor)


def span(name):
    return f'\n    let _ph_{name.lower()} = crate::probe::Span::begin(crate::probe::Kind::{name});'


def instrument(root):
    changed = {}

    def load(name):
        return (root / name).read_text('utf-8')

    def store(name, content):
        data = content.encode('utf-8')
        changed[name] = hashlib.sha256(data).hexdigest()
        (root / name).write_bytes(data)

    store('src-tauri/src/probe.rs', (HERE / 'probe.rs').read_text('utf-8'))
    host = 'src-tauri/src/lib.rs'
    source = insert(load(host), 'pub mod error;', 'mod probe;\n')
    source = insert(source, '    tauri::Builder::default()', '''    let Some(root) = isolated.as_ref() else { return; };
    let Some(name) = root.file_name().and_then(|name| name.to_str()) else { return; };
    if !name.starts_with("prompthub-native-v1-")
        || root.parent() != dunce::canonicalize(std::env::temp_dir()).ok().as_deref()
        || !probe::start(root) { return; }
''')
    source = insert(source, 'if matches!(event, tauri::RunEvent::Exit) {', '''
                if !probe::finish() { eprintln!("Incomplete diagnostic trace"); }''', after=True)
    store(host, source)
    for module, commands in {
        'mod': {'app_status': 'AppStatus', 'read_conn': 'ReadConnection'},
        'prompt': {'prompt_search': 'Search', 'prompt_counts': 'Counts',
                   'prompt_tag_list': 'TagList', 'prompt_update': 'Update'},
        'folder': {'folder_list': 'FolderList'},
        'prompt_type': {'prompt_type_list': 'TypeList'},
    }.items():
        path = f'src-tauri/src/commands/{module}.rs'
        source = load(path)
        for function, name in commands.items():
            start = source.index(f'fn {function}(')
            header = source[start:source.index('{', start) + 1]
            source = insert(source, header, span(name), after=True)
        store(path, source)

    path = 'src-tauri/src/services/prompt.rs'
    source = load(path)
    for anchor, name in [('    let mut distinct: HashSet<String> = HashSet::new();', 'EnumerateTags'),
                         ('    let mut tags = BTreeMap::new();', 'GroupTags'),
                         ('    let count_sql = format!("SELECT COUNT(*){from_sql}");', 'CountSql')]:
        source = insert(source, anchor, span(name) + '\n')
    source = insert(source, '    Ok(PromptCounts {', '    drop(_ph_grouptags);\n')
    source = insert(source, '    let field = query.sort_by.unwrap_or_default();',
                    '    drop(_ph_countsql);' + span('PageSql') + '\n')
    source = insert(source, '    let mut page = search(conn, query)?;', span('PresentRows'), after=True)
    store(path, source)

    path = 'src/runtime/index.ts'
    source = insert(load(path), '      let result: CommandResult<T>;', '''      const measured = ["app_status", "folder.list", "tag.list", "promptType.list", "prompt.search", "prompt.counts", "prompt.update"].includes(command);
      if (measured) performance.mark(`ph:${command}:send`);
''')
    source = insert(source, '        result = await invoke<CommandResult<T>>(command, args);',
                    '\n        if (measured) performance.mark(`ph:${command}:settle`);', after=True)
    store(path, source)
    path = 'src/features/prompts/promptStore.ts'
    source = load(path)
    for anchor, event in [
        ('      const [folders, tags, promptTypeDefinitions, page, countsOutcome] =', 'join:begin'),
        ('      if (searchSeq === searchGeneration) {', 'join:publish'),
        ('    clearTimeout(keywordTimer);', 'timer:cancel'),
        ('    keywordTimer = setTimeout(() => {', 'timer:schedule'),
        ('      keywordTimer = null;\n      void get().refreshPrompts();', 'timer:dispatch'),
        ('      set({\n        prompts: page.items,', 'page:publish'),
    ]:
        source = insert(source, anchor, f'    performance.mark("ph:{event}");\n')
    source = insert(source, '        ]);\n      if (loadSeq !== loadGeneration) return;',
                    '\n      performance.mark("ph:join:settled");', after=True)
    source = insert(source, '      const prompt = await api.updatePrompt(id, patch);',
                    '      if (patch.isFavorite !== undefined) performance.mark("ph:favorite:begin");\n')
    save = source.index('  savePrompt: async (id, patch) => {')
    end = source.index('  incrementUsage:', save)
    source = source[:save] + insert(source[save:end], '      return prompt;',
        '      if (patch.isFavorite !== undefined) performance.mark("ph:favorite:settled");\n') + source[end:]
    store(path, source)
    path = 'src/features/prompts/PromptsView.tsx'
    source = insert(load(path), 'import { useEffect, useMemo, useRef, useState }',
                    'import { useLayoutEffect } from "react";\n')
    mapping = 'prompts.map((prompt) => toLibraryItem(prompt, promptTypeDefinitions, t))'
    if source.count(mapping) != 1:
        raise ValueError('unexpected projection')
    source = source.replace(mapping, '''{
      performance.mark("ph:projection:begin");
      const items = ''' + mapping + ''';
      performance.mark("ph:projection:end");
      return items;
    }''')
    source = insert(source, '  const libraryScrollRef =', '''  useLayoutEffect(() => {
    performance.mark("ph:react:commit");
  }, [libraryItems, viewMode]);
''')
    store(path, source)
    return changed


def main():
    temp = Path(tempfile.gettempdir()).resolve()
    if any((p / '.git').exists() for p in (temp, *temp.parents)):
        raise ValueError('temporary directory must be outside Git')
    root = Path(tempfile.mkdtemp(prefix='ph-unscored-'))
    try:
        archive = root / 'pin.tar'
        subprocess.run(['git', '--no-replace-objects', 'archive', '--format=tar', '-o', archive,
                        PIN, 'src', 'src-tauri', 'scripts', 'skills/prompthub/evals', 'index.html',
                        'package.json', 'package-lock.json', 'tsconfig.json', 'tsconfig.node.json',
                        'vite.config.ts', 'tailwind.config.js', 'postcss.config.js'],
                       cwd=HERE.parents[2], check=True)
        with tarfile.open(archive) as source:
            source.extractall(root, filter='data')
        archive.unlink()
        manifest = {'scored': False, 'commit': PIN, 'files': instrument(root)}
        (root / 'unscored.json').write_text(json.dumps(manifest, sort_keys=True), 'utf-8')
    except BaseException:
        shutil.rmtree(root)
        raise
    print(root)


if __name__ == '__main__':
    main()
