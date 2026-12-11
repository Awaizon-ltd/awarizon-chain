'use client'

import Link from 'next/link'
import { AppWindow, ChevronRight, Plus } from 'lucide-react'
import Badge from '../ui/Badge'
import Button from '../ui/Button'
import { categoryLabel } from '../../constants'
import type { AppManifestData } from '../../lib/manifestApi'

export interface AppRow {
  manifestHash: string
  category: string
  registeredAt?: number
  metadataUri: string
  manifest: AppManifestData | null
}

export function AppIcon({ src, size = 40 }: { src?: string; size?: number }) {
  return (
    <span
      className="rounded-xl overflow-hidden bg-dev-surface2 border border-dev-border flex items-center justify-center flex-shrink-0"
      style={{ width: size, height: size }}
    >
      {src
        ? <img src={src} alt="" className="w-full h-full object-cover" />
        : <AppWindow className="w-1/2 h-1/2 text-dev-faint" />}
    </span>
  )
}

// Play Console–style "All apps" table.
export default function AppsTable({ apps, loading }: { apps: AppRow[]; loading?: boolean }) {
  if (loading) {
    return <div className="glass p-10 text-center text-sm text-dev-muted">Loading your apps…</div>
  }
  if (apps.length === 0) {
    return (
      <div className="glass p-10 text-center">
        <div className="mx-auto w-14 h-14 rounded-2xl bg-dev-surface2 flex items-center justify-center mb-4">
          <AppWindow className="w-7 h-7 text-dev-faint" />
        </div>
        <p className="font-semibold text-dev-text">No apps yet</p>
        <p className="text-sm text-dev-muted mt-1 mb-5">Create your first app to start reaching people.</p>
        <Link href="/apps/new"><Button><Plus className="w-4 h-4" /> Create app</Button></Link>
      </div>
    )
  }
  return (
    <div className="glass overflow-x-auto">
      <table className="w-full min-w-[560px] text-sm">
        <thead>
          <tr className="text-left text-dev-muted border-b border-dev-border">
            <th className="px-5 py-3 font-medium">App</th>
            <th className="px-3 py-3 font-medium">Category</th>
            <th className="px-3 py-3 font-medium">Status</th>
            <th className="px-3 py-3 font-medium">Works on</th>
            <th className="px-5 py-3" />
          </tr>
        </thead>
        <tbody className="divide-y divide-dev-border">
          {apps.map(app => (
            <tr key={app.manifestHash} className="hover:bg-dev-surface2 transition-colors">
              <td className="px-5 py-3">
                <Link href={`/apps/${app.manifestHash}`} className="flex items-center gap-3 min-w-0">
                  <AppIcon src={app.manifest?.media?.icon} />
                  <span className="min-w-0">
                    <span className="block font-medium text-dev-text truncate">{app.manifest?.name ?? 'Untitled app'}</span>
                    <span className="block text-xs text-dev-muted truncate max-w-[260px]">
                      {app.manifest?.shortDescription ?? ''}
                    </span>
                  </span>
                </Link>
              </td>
              <td className="px-3 py-3 text-dev-text">{categoryLabel(app.category)}</td>
              <td className="px-3 py-3"><Badge label="Published" variant="success" /></td>
              <td className="px-3 py-3 text-dev-muted capitalize">
                {app.manifest?.app?.platform?.join(', ') || '—'}
              </td>
              <td className="px-5 py-3 text-right">
                <Link href={`/apps/${app.manifestHash}`} className="inline-flex items-center gap-1 text-yellow-400 font-medium hover:underline">
                  Manage <ChevronRight className="w-4 h-4" />
                </Link>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}
