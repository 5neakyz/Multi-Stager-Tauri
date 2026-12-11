// CHANGELOG.md is bundled at build time and shown in Help → Changelog.
// Static content (not app state), so it is imported here rather than served
// by Rust. Only the subset of Markdown the changelog uses is understood:
// `## [version] - date`, `### Group`, `- item` (with indented continuation
// lines) and inline `code`.
import raw from '../../CHANGELOG.md?raw';

export interface Release {
  version: string;
  date: string | null;
  groups: { title: string; items: string[] }[];
}

export type Inline = { code: boolean; text: string };

export function parseChangelog(md: string): Release[] {
  const releases: Release[] = [];
  let rel: Release | null = null;
  let group: Release['groups'][number] | null = null;
  for (const line of md.split(/\r?\n/)) {
    const h2 = line.match(/^## \[([^\]]+)\](?:\s*-\s*(\S+))?/);
    if (h2) {
      rel = { version: h2[1], date: h2[2] ?? null, groups: [] };
      releases.push(rel);
      group = null;
      continue;
    }
    if (!rel) continue; // preamble
    const h3 = line.match(/^### (.+)/);
    if (h3) {
      group = { title: h3[1].trim(), items: [] };
      rel.groups.push(group);
      continue;
    }
    const item = line.match(/^- (.+)/);
    if (item) {
      if (!group) rel.groups.push((group = { title: '', items: [] }));
      group.items.push(item[1].trim());
    } else if (/^\s+\S/.test(line) && group?.items.length) {
      group.items[group.items.length - 1] += ' ' + line.trim();
    }
  }
  // Hide an empty [Unreleased] section.
  return releases.filter((r) => r.groups.length > 0);
}

/** Split `a \`b\` c` into text / code runs. */
export function inline(s: string): Inline[] {
  return s.split(/(`[^`]+`)/).filter(Boolean).map((t) =>
    t.startsWith('`') ? { code: true, text: t.slice(1, -1) } : { code: false, text: t.replace(/\*\*/g, '') },
  );
}

export const changelog: Release[] = parseChangelog(raw);
