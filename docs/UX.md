# UX

Summary of handbook Part VIII (§28–§34). The desktop shell is TASK 001b;
the reader is TASK 007 (PDF engine per ADR-013).

## Sections

Five top-level areas: **Home, Search, Library, Network, Settings**; plus the
reader. Settings sub-areas: General, Library, Storage, Privacy, Network,
Preservation, Sync, Identity, Export.

- **Home:** continue reading, recents, pending, favourite collections,
  active transfers, preservation alerts.
- **Search:** filters by type, author, year, language, DOI, ISBN,
  availability, verification, licence; results labelled reference / local
  file / remote document; grouped by Work.
- **Library:** All, Reading, Pending, Read, Favourites, Collections, Tags.
- **Reader:** PDF/EPUB, bookmarks, highlights, notes, index, in-document
  search, dark mode, position restore. No script execution, no automatic
  external navigation.
- **Network:** node status, connectivity, transfers, contributed quota,
  storage used, preserved items, tasks. No invented figures — ever.

## Rules (AGENTS.md §15)

Consistent design system; responsive; keyboard accessible; explicit
loading/empty/error states; no fake network status, peer counts or progress;
no hidden automatic sharing — storage contribution is always visible and
controllable. UI languages: Spanish/English.
