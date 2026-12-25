export const THEME_STORAGE_KEY = 'ai-hil:theme';
export const DEFAULT_THEME = 'flowos';

export const THEMES = [
  {
    id: 'flowos',
    name: 'Flowos',
    fullName: 'Flowos Alabaster',
    description: 'Warm alabaster · Signal Orange',
    isDark: false,
    swatch: {
      canvas: '#EFEFE8',
      card: '#FFFFFF',
      border: 'rgba(28, 31, 27, 0.12)',
      accent: '#F05832',
      ok: '#6D9470',
      ink: '#1C1F1B',
      muted: '#8B8F87',
    },
  },
  {
    id: 'obsidian',
    name: 'Obsidian',
    fullName: 'Obsidian Precision',
    description: 'Deep slate · Electric Sky',
    isDark: true,
    swatch: {
      canvas: '#0E1116',
      card: '#161B23',
      border: 'rgba(230, 234, 240, 0.14)',
      accent: '#38BDF8',
      ok: '#10B981',
      ink: '#E6EAF0',
      muted: '#7B8494',
    },
  },
  {
    id: 'paper',
    name: 'Blueprint',
    fullName: 'Blueprint Paper',
    description: 'Crisp Swiss light · Cobalt',
    isDark: false,
    swatch: {
      canvas: '#F2F5F9',
      card: '#FFFFFF',
      border: 'rgba(15, 23, 42, 0.12)',
      accent: '#2563EB',
      ok: '#0D9488',
      ink: '#0F172A',
      muted: '#64748B',
    },
  },
  {
    id: 'amber',
    name: 'Amber',
    fullName: 'Studio Amber',
    description: 'Espresso dark · Warm Amber',
    isDark: true,
    swatch: {
      canvas: '#141210',
      card: '#1E1B18',
      border: 'rgba(243, 239, 234, 0.14)',
      accent: '#F59E0B',
      ok: '#68A36D',
      ink: '#F3EFEA',
      muted: '#8E867B',
    },
  },
];

export const THEME_MAP = Object.fromEntries(THEMES.map((t) => [t.id, t]));
