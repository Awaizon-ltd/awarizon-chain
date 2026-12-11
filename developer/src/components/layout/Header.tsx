'use client'

import Link from 'next/link'
import { Menu, X, Sun, Moon, HelpCircle } from 'lucide-react'
import WalletButton from '../wallet/WalletButton'
import { useConsoleTheme } from '../../hooks/useConsoleTheme'

interface Props {
  sidebarOpen: boolean
  onToggleSidebar: () => void
}

export default function Header({ sidebarOpen, onToggleSidebar }: Props) {
  const { theme, toggle } = useConsoleTheme()

  return (
    <header className="fixed top-0 left-0 right-0 h-16 z-50
      border-b border-dev-border bg-dev-surface/90 backdrop-blur-xl
      flex items-center px-3 sm:px-5 gap-2 sm:gap-3">

      <button
        onClick={onToggleSidebar}
        aria-label="Toggle menu"
        className="md:hidden flex items-center justify-center w-10 h-10 rounded-full
          text-dev-muted hover:text-dev-text hover:bg-dev-surface2 flex-shrink-0 transition-colors"
      >
        {sidebarOpen ? <X className="w-5 h-5" /> : <Menu className="w-5 h-5" />}
      </button>

      <Link href="/dashboard" className="flex items-center gap-2.5 flex-shrink-0 min-w-0">
        <div className="w-8 h-8 rounded-lg bg-black flex items-center justify-center p-1 flex-shrink-0">
          <img src="/logo.png" alt="Awarizon" className="w-full h-full object-contain" />
        </div>
        <span className="truncate text-[17px] text-dev-text">
          <span className="font-semibold">Awarizon</span>
          <span className="text-dev-muted"> Console</span>
        </span>
      </Link>

      <div className="flex-1" />

      <Link
        href="/docs"
        aria-label="Help"
        title="Help & guides"
        className="hidden sm:flex items-center justify-center w-10 h-10 rounded-full
          text-dev-muted hover:text-dev-text hover:bg-dev-surface2 transition-colors"
      >
        <HelpCircle className="w-5 h-5" />
      </Link>
      <button
        onClick={toggle}
        aria-label={theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'}
        title={theme === 'dark' ? 'Light mode' : 'Dark mode'}
        className="flex items-center justify-center w-10 h-10 rounded-full
          text-dev-muted hover:text-dev-text hover:bg-dev-surface2 transition-colors"
      >
        {theme === 'dark' ? <Sun className="w-5 h-5" /> : <Moon className="w-5 h-5" />}
      </button>
      <WalletButton />
    </header>
  )
}
