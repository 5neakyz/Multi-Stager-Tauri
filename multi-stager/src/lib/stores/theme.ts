import { writable } from 'svelte/store';
import { browser } from '$app/environment';

export const themes = {
  light: {
    label: 'Light',
    bg: '#f5f7fb',
    text: '#121826',
    navBg: '#eaf0ff',
    link: '#1d4ed8',
    border: 'rgba(15, 23, 42, 0.12)',
    btnBg: '#dfe9ff',
    btnText: '#122033',
    btnBorder: 'rgba(29, 78, 216, 0.15)',
    btnHoverBg: '#cfe0ff',
    bgUnlit: '#e5e7eb',
    bgLit: '#93c5fd'
  },
  marathon: {
    label: 'Marathon',
    bg: '#0b0b0d',
    text: 'rgba(164, 203, 22, 0.9)',
    navBg: '#131316',
    link: 'rgba(164, 203, 22, 0.9)',
    border: 'rgba(164, 203, 22, 0.2)',
    btnBg: '#1f1f22',
    btnText: 'rgba(164,203,22,0.95)',
    btnBorder: 'rgba(164,203,22,0.12)',
    btnHoverBg: '#313135',
    bgUnlit: '#1e1f24',
    bgLit: '#646778'
  },
  midnight: {
    label: 'Midnight',
    bg: '#090b14',
    text: '#dfe7ff',
    navBg: '#111827',
    link: '#8ab4ff',
    border: 'rgba(138, 180, 255, 0.24)',
    btnBg: '#1a2335',
    btnText: '#edf4ff',
    btnBorder: 'rgba(138,180,255,0.18)',
    btnHoverBg: '#27324a',
    bgUnlit: '#1e293b',
    bgLit: '#60a5fa'
  },
  forest: {
    label: 'Forest',
    bg: '#f3f8f2',
    text: '#172b1d',
    navBg: '#dfeee1',
    link: '#186b45',
    border: 'rgba(24, 107, 69, 0.18)',
    btnBg: '#d7f0dc',
    btnText: '#163f2b',
    btnBorder: 'rgba(24,107,69,0.15)',
    btnHoverBg: '#c5e7cd',
    bgUnlit: '#cfe7d7',
    bgLit: '#4d9a6d'
  },
  sunset: {
    label: 'Sunset',
    bg: '#fff5f1',
    text: '#332016',
    navBg: '#ffe5dc',
    link: '#b45309',
    border: 'rgba(180, 83, 9, 0.18)',
    btnBg: '#f7d8bf',
    btnText: '#3b1d0c',
    btnBorder: 'rgba(180,83,9,0.16)',
    btnHoverBg: '#f1c7a1',
    bgUnlit: '#f6d0bb',
    bgLit: '#f59e0b'
  },
  contrast: {
    label: 'High Contrast',
    bg: '#000000',
    text: '#f5f5f5',
    navBg: '#111111',
    link: '#ffffff',
    border: 'rgba(255, 255, 255, 0.25)',
    btnBg: '#1a1a1a',
    btnText: '#ffffff',
    btnBorder: 'rgba(255,255,255,0.35)',
    btnHoverBg: '#2a2a2a',
    bgUnlit: '#262626',
    bgLit: '#a3e635'
  }
} as const;

export type ThemeName = keyof typeof themes;
const STORAGE_KEY = 'theme';

function getInitialTheme(): ThemeName {
  if (!browser) return 'light';

  const savedTheme = localStorage.getItem(STORAGE_KEY) as ThemeName | null;
  return savedTheme && savedTheme in themes ? savedTheme : 'light';
}

export const theme = writable<ThemeName>(getInitialTheme());

function applyTheme(themeName: ThemeName) {
  if (!browser) return;

  const root = document.documentElement;
  const palette = themes[themeName];

  root.setAttribute('data-theme', themeName);

  Object.entries(palette).forEach(([key, value]) => {
    const cssVariable = key === 'label' ? null : `--${key.replace(/[A-Z]/g, (match) => `-${match.toLowerCase()}`)}`;
    if (cssVariable) {
      root.style.setProperty(cssVariable, String(value));
    }
  });
}

if (browser) {
  applyTheme(getInitialTheme());

  theme.subscribe((themeName) => {
    try {
      localStorage.setItem(STORAGE_KEY, themeName);
    } catch (error) {
      // ignore storage errors in restricted environments
    }
    applyTheme(themeName);
  });
}

export const setTheme = (themeName: ThemeName) => theme.set(themeName);

export default theme;
