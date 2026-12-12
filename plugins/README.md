# 900PDF Plugin System

> **Status: Manifest validation proof of concept**
>
> Current Sprint 12 builds do not load plugin JavaScript, do not register plugin UI, and do not provide a plugin registry/runtime. The implemented surface only discovers local `manifest.json` files, validates their metadata and declared capabilities, and reports a blocked load result unless a managed admin policy explicitly allows the plugin ID and every requested capability. Even allowlisted manifests remain blocked while signed-plugin verification and runtime execution are unimplemented.
>
> If you are interested in building a future plugin or contributing to the runtime implementation, please open an [issue](https://github.com/900Labs/900pdf/issues) describing your idea or question.

---

## Overview

The intended 900PDF plugin system will let the community extend the application's functionality without modifying the core codebase. Current builds are not at that stage. They only inspect local plugin manifests under the user's application data directory.

Future plugins may be written in **JavaScript/TypeScript** and run in an isolated context inside the application's WebView. Current builds never execute the `main` bundle declared in a manifest. There is also no network capability, no arbitrary filesystem capability, and no plugin API object exposed to third-party code.

---

## Architecture

```
900PDF Core (Rust + Svelte)
        │
        └── Plugin Manifest Inspector (Rust)
              └── Scans plugins/ directory on explicit inspection
                  Validates manifest.json
                  Checks admin policy allowlists
                  Returns blocked load results
```

### Current Manifest Inspection Sequence

1. A native policy command scans the local plugins directory.
2. For each subdirectory containing a `manifest.json`, the Rust backend parses and validates manifest fields.
3. The plugin's declared capabilities are checked against the active local admin policy.
4. If runtime is disabled, the plugin is reported as `blockedByRuntime`.
5. If the plugin ID or capabilities are not allowlisted, the plugin is reported as `blockedByPolicy`.
6. If the manifest is allowlisted, it is still reported as `validatedManifestBlocked` because signed-plugin verification and runtime execution are not implemented.

No JavaScript bundle is loaded in current builds.

### Plugin Directory Location

Plugins are stored in the user's application data directory:

| Platform | Path |
|---|---|
| Windows | `%APPDATA%\900PDF\plugins\` |
| macOS | `~/Library/Application Support/900PDF/plugins/` |
| Linux | `~/.local/share/900PDF/plugins/` |

Each plugin lives in its own subdirectory:

```
plugins/
├── my-word-count/
│   ├── manifest.json    ← required
│   ├── index.js         ← main plugin bundle
│   └── icon.svg         ← optional plugin icon
├── annotation-export/
│   ├── manifest.json
│   └── index.js
└── ...
```

---

## Plugin Manifest Format

Every plugin must have a `manifest.json` file at its root. This file describes the plugin and declares what permissions it needs.

### Full Schema

```json
{
  "id": "com.example.my-plugin",
  "name": "My Plugin",
  "version": "1.0.0",
  "description": "A brief description of what this plugin does.",
  "author": "Your Name <you@example.com>",
  "license": "MIT",
  "homepage": "https://github.com/you/900pdf-my-plugin",

  "900pdf_api_version": "1",
  "min_900pdf_version": "1.1.0",

  "main": "index.js",
  "icon": "icon.svg",

  "capabilities": [
    "document.read",
    "annotations.read",
    "annotations.write",
    "ui.toolbar",
    "ui.sidebar"
  ],

  "contributes": {
    "toolbar_buttons": [
      {
        "id": "my-plugin.count-words",
        "label": "Word Count",
        "tooltip": "Count words in the current document",
        "icon": "icons/count.svg",
        "action": "countWords"
      }
    ],
    "sidebar_panels": [
      {
        "id": "my-plugin.panel",
        "label": "Word Count",
        "icon": "icons/panel.svg",
        "component": "WordCountPanel"
      }
    ],
    "menu_items": [],
    "export_formats": []
  }
}
```

### Field Reference

| Field | Required | Description |
|---|---|---|
| `id` | Yes | Unique identifier in reverse-domain format (e.g., `com.yourname.plugin-name`) |
| `name` | Yes | Human-readable plugin name shown in the plugin manager |
| `version` | Yes | Semantic version string (e.g., `1.0.0`) |
| `description` | Yes | One or two sentences describing what the plugin does |
| `author` | Yes | Name and optional email of the plugin author |
| `license` | Yes | SPDX license identifier (e.g., `MIT`, `Apache-2.0`) |
| `homepage` | No | URL to the plugin's website or repository |
| `900pdf_api_version` | Yes | Plugin API version this plugin targets. Currently `"1"`. |
| `min_900pdf_version` | Yes | Minimum 900PDF version required (e.g., `"1.1.0"`) |
| `main` | Yes | Relative path to the future JavaScript bundle. Current builds validate the path only and do not execute it. |
| `icon` | No | Path to an SVG icon shown in the plugin manager |
| `capabilities` | Yes | Array of capability strings the plugin needs (see below) |
| `contributes` | Yes | Declares what UI elements the plugin adds |

### Capabilities

Plugins must declare which capabilities they use. Current builds validate these strings and compare them to admin policy allowlists.

| Capability | What it allows |
|---|---|
| `document.read` | Read document metadata, page count, and rendered page bitmaps |
| `document.write` | Modify pages (requires explicit user approval per action) |
| `annotations.read` | Read existing annotations on the current document |
| `annotations.write` | Create, modify, and delete annotations |
| `ui.toolbar` | Add buttons to the main toolbar |
| `ui.sidebar` | Add a panel to the sidebar |
| `ui.menu` | Add items to the application menus |
| `storage.read` | Read plugin-specific stored data (scoped to the plugin's namespace) |
| `storage.write` | Write plugin-specific stored data (scoped to the plugin's namespace) |
| `export` | Register a new export format available in the export menu |

Plugins cannot request access to arbitrary file paths, the network, or system resources outside the above list.

---

## Plugin API Reference

This section is a future runtime contract. Current builds do not expose a `ninehundredPdf` API object and do not call plugin code.

### Document API (`ninehundredPdf.document`)

```typescript
interface DocumentAPI {
  /**
   * Returns metadata about the currently open document.
   * Requires: document.read
   */
  getMetadata(): Promise<DocumentMetadata>;

  /**
   * Returns the number of pages in the current document.
   * Requires: document.read
   */
  getPageCount(): Promise<number>;

  /**
   * Returns the extracted text content of a page.
   * Requires: document.read
   */
  getPageText(pageIndex: number): Promise<string>;
}

interface DocumentMetadata {
  title: string | null;
  author: string | null;
  subject: string | null;
  keywords: string | null;
  pageCount: number;
  fileSize: number;  // bytes
}
```

### Annotations API (`ninehundredPdf.annotations`)

```typescript
interface AnnotationsAPI {
  /**
   * Returns all annotations on a given page.
   * Requires: annotations.read
   */
  getAnnotations(pageIndex: number): Promise<Annotation[]>;

  /**
   * Creates a new annotation.
   * Requires: annotations.write
   */
  createAnnotation(annotation: NewAnnotation): Promise<Annotation>;

  /**
   * Deletes an annotation by ID.
   * Requires: annotations.write
   */
  deleteAnnotation(annotationId: string): Promise<void>;
}
```

### UI API (`ninehundredPdf.ui`)

```typescript
interface UIAPI {
  /**
   * Shows a toast notification at the bottom of the screen.
   */
  showToast(message: string, type?: 'info' | 'success' | 'error'): void;

  /**
   * Opens a modal dialog with a custom HTML message.
   * Returns the user's response ('ok' | 'cancel').
   */
  showDialog(options: DialogOptions): Promise<'ok' | 'cancel'>;
}
```

### Storage API (`ninehundredPdf.storage`)

```typescript
interface StorageAPI {
  /**
   * Gets a stored value by key.
   * Storage is scoped to this plugin's namespace.
   * Requires: storage.read
   */
  get(key: string): Promise<unknown>;

  /**
   * Sets a stored value by key.
   * Requires: storage.write
   */
  set(key: string, value: unknown): Promise<void>;

  /**
   * Deletes a stored value by key.
   * Requires: storage.write
   */
  delete(key: string): Promise<void>;
}
```

---

## Example Plugin Walkthrough

This walkthrough documents the intended future plugin shape. Current Sprint 12
builds validate the manifest but do not execute `index.js`, inject
`ninehundredPdf`, mount toolbar buttons, or call plugin actions.

Here is an example of a future plugin that counts the words in the current document and displays the result.

### Directory Structure

```
word-count-plugin/
├── manifest.json
├── index.js
└── icon.svg
```

### `manifest.json`

```json
{
  "id": "com.900labs.word-count",
  "name": "Word Count",
  "version": "1.0.0",
  "description": "Counts the total words across all pages of the current document.",
  "author": "Plugin Maintainer <maintainer@example.com>",
  "license": "Apache-2.0",
  "900pdf_api_version": "1",
  "min_900pdf_version": "1.1.0",
  "main": "index.js",
  "icon": "icon.svg",
  "capabilities": ["document.read", "ui.toolbar"],
  "contributes": {
    "toolbar_buttons": [
      {
        "id": "word-count.button",
        "label": "Word Count",
        "tooltip": "Count all words in this document",
        "icon": "icon.svg",
        "action": "runWordCount"
      }
    ]
  }
}
```

### `index.js`

```javascript
// 900PDF Word Count Plugin
// Future runtime only: current builds do not inject this API or run this file.

async function runWordCount() {
  const pageCount = await ninehundredPdf.document.getPageCount();
  let totalWords = 0;

  for (let i = 0; i < pageCount; i++) {
    const text = await ninehundredPdf.document.getPageText(i);
    // Count words: split on whitespace, filter empty strings
    const words = text.split(/\s+/).filter(w => w.length > 0);
    totalWords += words.length;
  }

  ninehundredPdf.ui.showDialog({
    title: 'Word Count',
    message: `This document contains approximately <strong>${totalWords.toLocaleString()}</strong> words across ${pageCount} pages.`,
    confirmLabel: 'Close',
  });
}

// Register the action declared in the manifest
ninehundredPdf.registerAction('runWordCount', runWordCount);
```

That is the intended future plugin shape. In current builds, the manifest can be
validated and policy-checked, but `runWordCount` is never called.

---

## Distributing Plugins

### Manual Installation

For current builds, manual installation only makes a manifest visible to the
local inspector. It does not activate plugin code. Users can place a plugin
directory by:

1. Downloading your plugin's directory (or a `.zip` file containing it)
2. Placing it in the 900PDF plugins directory for their platform (see [Plugin Directory Location](#plugin-directory-location) above)
3. Using the native policy/plugin inspection surface in a managed build

### Plugin Registry

No plugin registry or built-in plugin manager exists in current builds. A future
registry may be considered after signed-plugin verification, sandboxed runtime
loading, and admin policy enforcement are implemented.

Until then, do not publish install instructions that imply 900PDF can download,
trust, or execute third-party plugins.

### Naming Guidelines

- Use a clear, descriptive name
- Use a reverse-domain `id` that you control (e.g., `com.yourname.plugin-name`)
- Do not use "900PDF" in your plugin's name in a way that implies official status (e.g., "900PDF Pro" is not acceptable; "Word Count for 900PDF" is fine)

---

## Development Tips

- **Test with a fresh plugin directory** to make sure your `manifest.json` is correct
- **Keep future plugins small.** Bundle code into a single `index.js` only after a runtime exists.
- **Handle errors gracefully.** Future plugin code should catch errors and surface user-friendly messages.
- **Test with large documents.** Future plugin code should avoid blocking the UI.
- **Write documentation.** Include a README in your plugin repository explaining what it does and how to use it

---

If you have questions about the future plugin API or want to discuss the architecture, open a [GitHub issue](https://github.com/900Labs/900pdf/issues) describing your question or proposal.
