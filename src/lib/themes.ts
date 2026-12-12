// Theme registry: what the Settings picker lists and which style family each
// theme belongs to. The colours live in CSS (app.css / marathon.css); the
// swatches here are only for the picker cards.
//
// The "marathon" family is the "Runner Terminal" style from docs/design.md.
// It is heavily inspired by the art direction of Bungie's Marathon (2026) and
// is not an original design. No Marathon logos, art or proprietary fonts are used.
import type { Theme } from './types';

export type ThemeFamily = 'vscode' | 'marathon';

export interface ThemeInfo {
  id: Theme;
  family: ThemeFamily;
  name: string;
  blurb: string;
  /** Picker swatch: background, panel, accent, signal. */
  swatch: [string, string, string, string];
}

export const THEMES: ThemeInfo[] = [
  // ---- Marathon-inspired ("Runner Terminal", docs/design.md §3) ----
  {
    id: 'defaultrunner',
    family: 'marathon',
    name: 'DefaultRunner',
    blurb: 'Lime on charcoal. The default.',
    swatch: ['#131316', '#1F1F23', '#C0FE04', '#CC88F0'],
  },
  {
    id: 'greenrunner',
    family: 'marathon',
    name: 'GreenRunner',
    blurb: 'Green on graphite. Cold and bureaucratic.',
    swatch: ['#1A1A1E', '#201F24', '#00D64C', '#E9EBED'],
  },
  {
    id: 'purplerunner',
    family: 'marathon',
    name: 'PurpleRunner',
    blurb: 'Lilac on violet ink, with a lime pop.',
    swatch: ['#17151B', '#211D24', '#CC88F0', '#C0FE04'],
  },
  {
    id: 'redrunner',
    family: 'marathon',
    name: 'RedRunner',
    blurb: 'Red alert on blackout.',
    swatch: ['#110F11', '#1D191C', '#EC131F', '#E5E5E6'],
  },
  {
    id: 'invertedrunner',
    family: 'marathon',
    name: 'InvertedRunner',
    blurb: 'Inverted: black ink on solid lime.',
    swatch: ['#C0FE04', '#B1EC04', '#0B0C0A', '#7A2BD9'],
  },
  {
    id: 'pinkrunner',
    family: 'marathon',
    name: 'PinkRunner',
    blurb: 'Fungal pink on deep teal.',
    swatch: ['#0C201D', '#142B27', '#E8487F', '#BCF519'],
  },
  // ---- VS Code (Dark / Light Modern) ----
  {
    id: 'dark',
    family: 'vscode',
    name: 'Dark Modern',
    blurb: "VS Code's default dark theme.",
    swatch: ['#1F1F1F', '#181818', '#0078D4', '#CCCCCC'],
  },
  {
    id: 'light',
    family: 'vscode',
    name: 'Light Modern',
    blurb: "VS Code's default light theme.",
    swatch: ['#FFFFFF', '#F8F8F8', '#005FB8', '#3B3B3B'],
  },
  {
    id: 'system',
    family: 'vscode',
    name: 'System',
    blurb: 'Dark or Light Modern, following Windows.',
    swatch: ['#1F1F1F', '#FFFFFF', '#0078D4', '#005FB8'],
  },
];

export const DEFAULT_THEME: Theme = 'defaultrunner';

export function familyOf(t: Theme): ThemeFamily {
  return THEMES.find((x) => x.id === t)?.family ?? 'vscode';
}

export const MARATHON_CREDIT =
  "The Runner Terminal themes are heavily inspired by the art direction of Bungie's Marathon. " +
  'The colour palettes are not my own design: the look belongs to Bungie. ' +
  'No Marathon logos, artwork or proprietary fonts are used.';
