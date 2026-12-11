'use client'

import { useEffect, useState } from 'react'
import Link from 'next/link'
import { Plus, Search } from 'lucide-react'
import { useWalletStore } from '../store/walletStore'
import Button from '../components/ui/Button'
import PageHeader from '../components/ui/PageHeader'
import AppsTable, { type AppRow } from '../components/apps/AppsTable'
import { fetchManifests } from '../lib/manifestApi'

export default function Apps() {
  const { provider, address } = useWalletStore()
  const [apps, setApps] = useState<AppRow[]>([])
  const [loading, setLoading] = useState(true)
  const [query, setQuery] = useState('')

  useEffect(() => {
    // Reset so a previous account's apps never linger.
    setApps([])
    setLoading(true)
    async function load() {
      if (!provider || !address) return
      try {
        const list = await provider.apps.list(address)
        const manifests = await fetchManifests(list.map((a: any) => a.metadataUri))
        setApps(list.map((a: any) => ({ ...a, manifest: manifests[a.metadataUri] ?? null })))
      } catch {}
      setLoading(false)
    }
    load()
  }, [provider, address])

  const q = query.trim().toLowerCase()
  const shown = q
    ? apps.filter(a => (a.manifest?.name ?? '').toLowerCase().includes(q))
    : apps

  return (
    <div className="space-y-6">
      <PageHeader
        title="All apps"
        subtitle="Everything you've published. Open an app to see how it's doing or start a campaign."
        action={<Link href="/apps/new"><Button><Plus className="w-4 h-4" /> Create app</Button></Link>}
      />
      {apps.length > 3 && (
        <div className="relative max-w-sm">
          <Search className="w-4 h-4 absolute left-4 top-1/2 -translate-y-1/2 text-dev-faint" />
          <input
            value={query}
            onChange={e => setQuery(e.target.value)}
            placeholder="Search your apps"
            className="field pl-11 rounded-full"
          />
        </div>
      )}
      <AppsTable apps={shown} loading={loading} />
    </div>
  )
}
