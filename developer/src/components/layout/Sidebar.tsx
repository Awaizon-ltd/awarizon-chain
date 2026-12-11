'use client'

import Link from 'next/link'
import { usePathname } from 'next/navigation'
import {
  Home, AppWindow, Megaphone, BarChart3, Coins,
  UserCircle2, BookOpen, ExternalLink, Plus,
} from 'lucide-react'
import { EXPLORER_URL } from '../../constants'

const MAIN = [
  { path: '/dashboard', icon: Home, label: 'Home' },
  { path: '/apps', icon: AppWindow, label: 'Apps' },
  { path: '/campaigns', icon: Megaphone, label: 'Campaigns' },
  { path: '/analytics', icon: BarChart3, label: 'Statistics' },
]

const MORE = [
  { path: '/tokens', icon: Coins, label: 'Create a token' },
  { path: '/account', icon: UserCircle2, label: 'Developer account' },
]

interface Props {
  open: boolean
  onClose: () => void
}

function NavLink({ path, icon: Icon, label, active }: {
  path: string; icon: typeof Home; label: string; active: boolean
}) {
  return (
    <Link
      href={path}
      className={`flex items-center gap-3 pl-4 pr-3 py-2.5 rounded-full text-sm
        font-medium transition-colors ${
        active
          ? 'bg-yellow-400/10 text-yellow-400'
          : 'text-dev-muted hover:text-dev-text hover:bg-dev-surface2'
      }`}
    >
      <Icon className="w-[18px] h-[18px]" />
      {label}
    </Link>
  )
}

export default function Sidebar({ open, onClose }: Props) {
  const pathname = usePathname() ?? ''
  const isActive = (path: string) =>
    path === '/apps'
      ? pathname === '/apps' || (pathname.startsWith('/apps/') && pathname !== '/apps/new')
      : pathname === path || pathname.startsWith(path + '/')

  return (
    <>
      {open && (
        <div
          className="fixed inset-0 top-16 z-40 bg-black/40 md:hidden"
          onClick={onClose}
        />
      )}

      <aside className={`
        fixed left-0 top-16 bottom-0 z-40 w-64
        border-r border-dev-border bg-dev-surface
        flex flex-col transition-transform duration-200 ease-out
        ${open ? 'translate-x-0' : '-translate-x-full'}
        md:translate-x-0
      `}>
        <div className="p-4 pb-2">
          <Link
            href="/apps/new"
            className="flex items-center justify-center gap-2 w-full py-3 rounded-2xl
              bg-dev-lime text-dev-ink text-sm font-semibold hover:brightness-95
              shadow-sm transition"
          >
            <Plus className="w-4 h-4" /> Create app
          </Link>
        </div>

        <nav className="flex-1 px-3 py-2 space-y-0.5 overflow-y-auto">
          {MAIN.map(item => (
            <NavLink key={item.path} {...item} active={isActive(item.path)} />
          ))}

          <p className="px-4 pt-5 pb-2 text-xs font-medium text-dev-faint">
            More tools
          </p>
          {MORE.map(item => (
            <NavLink key={item.path} {...item} active={isActive(item.path)} />
          ))}
        </nav>

        <div className="p-3 border-t border-dev-border space-y-0.5">
          <Link
            href="/docs"
            className="flex items-center gap-3 pl-4 pr-3 py-2.5 rounded-full text-sm
              text-dev-muted hover:text-dev-text hover:bg-dev-surface2 transition-colors"
          >
            <BookOpen className="w-[18px] h-[18px]" /> Help & guides
          </Link>
          <a
            href={EXPLORER_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="flex items-center gap-3 pl-4 pr-3 py-2.5 rounded-full text-sm
              text-dev-muted hover:text-dev-text hover:bg-dev-surface2 transition-colors"
          >
            <ExternalLink className="w-[18px] h-[18px]" /> Network explorer
          </a>
        </div>
      </aside>
    </>
  )
}
