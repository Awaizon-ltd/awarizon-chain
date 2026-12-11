/** @type {import('tailwindcss').Config} */
// Colors are CSS variables (see globals.css) so the console can switch
// between light (default, Play Console–style) and dark. `yellow-400/500`
// are kept as names for the brand accent so existing classes recolor
// to the Awarizon yellow-green without touching every file.
const v = (name) => `rgb(var(--${name}) / <alpha-value>)`

module.exports = {
  darkMode: 'class',
  content: ['./src/**/*.{js,ts,jsx,tsx}'],
  theme: {
    extend: {
      colors: {
        yellow: {
          300: v('dev-accent'),
          400: v('dev-accent'),
          500: v('dev-accent-strong'),
        },
        dev: {
          bg: v('dev-bg'),
          surface: v('dev-surface'),
          surface2: v('dev-surface2'),
          border: v('dev-border'),
          text: v('dev-text'),
          muted: v('dev-muted'),
          faint: v('dev-faint'),
          lime: v('dev-lime'),
          ink: v('dev-ink'),
        },
      },
      boxShadow: {
        yellow: '0 1px 2px rgb(0 0 0 / 0.08)',
        card: '0 1px 3px rgb(0 0 0 / 0.06), 0 1px 2px rgb(0 0 0 / 0.04)',
      },
    },
  },
  plugins: [],
}
