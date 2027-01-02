# PromptHub

PromptHub is a local-first desktop prompt library with immutable revision history, prompt-to-prompt references, and outcome evaluation.

## Language

**Prompt**:
A saved reusable prompt record together with its content, metadata, variables, **Revision** history, and **Reference** links.
_Avoid_: Item, entry, snippet, template

**Active Library**:
The set of non-trashed **Prompts** shown in the main Library view, indexed for full-text search, counted in the sidebar and Dashboard, exported in portable bundles, and exposed to the local helper.
_Avoid_: Main list, live prompts, normal prompts

**Trash**:
An exclusive holding view for soft-deleted **Prompts** that preserves their **Revision** history, metadata, and linked records until manually **Restored** or **Permanently Deleted**.
_Avoid_: Recycle Bin, Rubbish, Archive, Deleted folder

**Move to Trash**:
The reversible action of soft-deleting one or more **Prompts** out of the **Active Library** into **Trash** without destroying their **Revision** history or linked records.
_Avoid_: Soft delete, archive, hide

**Restore**:
Returning one or more **Prompts** from **Trash** back to the **Active Library** with their **Revision** history, tags, metadata, surviving folder assignment, and incoming **References** intact.
_Avoid_: Undelete, recover, unarchive

**Permanent Delete**:
Irreversibly removing one or more trashed **Prompts** and their dependent **Revision** history and records from local storage.
_Avoid_: Hard delete, purge, erase, force delete

**Empty Trash**:
**Permanently Deleting** every **Prompt** currently in **Trash** in one explicit, confirmed operation.
_Avoid_: Clear trash, wipe bin, purge all

**Duplicate**:
Creating a new **Prompt** from an existing committed **Prompt** after explicit user confirmation of its title, starting fresh **Revision** history and zero usage count.
_Avoid_: Clone, copy prompt

**Revision**:
An immutable point-in-time snapshot of a **Prompt** recorded on creation, meaningful saves, and rollbacks.
_Avoid_: Version snapshot, commit

**Reference**:
A `@@Title` link from one **Prompt** to another resolved by target identity and expanded during clipboard copy.
_Avoid_: Mention, include, embed

**Prompt Context Menu**:
The pointer-anchored or keyboard-triggered (`Shift+F10` or Menu key) action menu opened on a **Prompt** row or card in List or Grid view.
_Avoid_: Right-click popup, dropdown, action sheet

**Target Agent**:
An AI agent or coding tool (such as Claude Code, Codex, or Cursor) that a **Prompt** is intended for; a **Prompt** may carry zero or more **Target Agents**.
_Avoid_: Agent tag, platform, tool label

**Target Model**:
An AI model (such as GPT-5.4 or Claude Opus 4.6) that a **Prompt** is tuned for; a **Prompt** may carry zero or more **Target Models**.
_Avoid_: Model tag, LLM label, engine

**Classification**:
The combined **Target Agent** and **Target Model** assignments attached to a **Prompt** as public organizational metadata.
_Avoid_: Category, taxonomy, preset group

**Classification Badge**:
A compact visual indicator on a **Prompt** row, card, or **Prompt Editor** identifying an assigned **Target Agent** or **Target Model**, folding overflow into a count marker.
_Avoid_: Pill tag, chip label, status badge

**Library Filter Bar**:
The top-level filter controls in the **Active Library** for narrowing **Prompts** by **Target Agent** or **Target Model** (including unassigned **Prompts**), reflected as removable scope chips.
_Avoid_: Filter dropdown, search filter header

**Prompt Editor**:
The modal workspace opened to create or edit an unlocked **Prompt**, presenting its title, **Classification**, content definition, and auxiliary authoring and **Revision** tabs.
_Avoid_: Edit popup, prompt dialog, detail modal
