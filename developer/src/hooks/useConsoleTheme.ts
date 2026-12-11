'use client'

import { useEffect, useState } from 'react'

export type ConsoleTheme = 'light' | 'dark'
const KEY = 'awz-console-theme'

function current(): ConsoleTheme {
  if (typeof document === 'undefined') return 'light'
  return document.documentElement.classList.contains('dark') ? 'dark' : 'light'
}

// Light is the default. The saved choice is applied before first paint
// by the inline script in app/layout.tsx; this hook only reads/toggles it.
export function useConsoleTheme() {
  const [theme, setTheme] = useState<ConsoleTheme>('light')

  useEffect(() => {
    setTheme(current())
    const obs = new MutationObserver(() => setTheme(current()))
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ['class'] })
    return () => obs.disconnect()
  }, [])

  const toggle = () => {
    const next: ConsoleTheme = current() === 'dark' ? 'light' : 'dark'
    document.documentElement.classList.toggle('dark', next === 'dark')
    try { localStorage.setItem(KEY, next) } catch {}
  }

  return { theme, toggle }
}

// Chart colors (SVG attributes can't read CSS variables).
export function chartColors(theme: ConsoleTheme) {
  return theme === 'dark'
    ? { grid: '#282B24', axis: '#969B8E', bar: '#C5F82A', bar2: '#6B8F12', tooltipBg: '#121310', tooltipBorder: '#282B24', text: '#F0F2EA' }
    : { grid: '#E1E4DA', axis: '#5F6458', bar: '#9ACD12', bar2: '#567A00', tooltipBg: '#FFFFFF', tooltipBorder: '#E1E4DA', text: '#14160F' }
}
