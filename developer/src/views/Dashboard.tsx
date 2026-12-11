'use client'

import { useEffect, useState } from 'react'
import Link from 'next/link'
import {
  Check, ChevronRight, AppWindow, Megaphone, Users, Plus, Sparkles,
} from 'lucide-react'
import { useWalletStore } from '../store/walletStore'
import StatCard from '../components/ui/StatCard'
import Button from '../components/ui/Button'
import PageHeader from '../components/ui/PageHeader'
import SignInPrompt from '../components/SignInPrompt'
import AppsTable, { type AppRow } from '../components/apps/AppsTable'
import { fetchManifests } from '../lib/manifestApi'
import { INDEXER_ENDPOINT } from '../constants'

function timeAgo(ts?: number): string {
  if (!ts) return ''
  const ms = ts < 1e12 ? ts * 1000 : ts
  const s = Math.floor((Date.now() - ms) / 1000)
  if (s < 60) return 'just now'
  if (s < 3600) return `${Math.floor(s / 60)} min ago`
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`
  return `${Math.floor(s / 86400)} d ago`
}

const EVENT_TEXT: Record<string, string> = {
  created: 'Campaign launched',
  delivered: 'App sent to people',
  engaged: 'Someone opened your app',
  expired: 'Campaign ended',
  cancelled: 'Campaign stopped',
}

export default function Dashboard() {
  const { provider, connected, address, name } = useWalletStore()

  const [devStatus, setDevStatus] = useState<any>(null)
  const [apps, setApps] = useState<AppRow[]>([])
  const [events, setEvents] = useState<any[]>([])
  const [loading, setLoading] = useState(true)

  useEffect(() => {
    // Reset first so the previous account's data never shows for a new one.
    setDevStatus(null)
    setApps([])
    setEvents([])
    setLoading(true)

    async function load() {
      if (!provider || !address) return
      try {
        const status = await provider.developer.status(address)
        setDevStatus(status)
        if (status) {
          const list = await provider.apps.list(address)
          const manifests = await fetchManifests(list.map((a: any) => a.metadataUri))
          setApps(list.map((a: any) => ({ ...a, manifest: manifests[a.metadataUri] ?? null })))
        }
        const res = await fetch(`${INDEXER_ENDPOINT}/campaign-events?developer=${address}&limit=6`)
          .then(r => r.json()).catch(() => ({ events: [] }))
        setEvents(res.events ?? [])
      } catch {}
      setLoading(false)
    }
    load()
  }, [provider, address])

  if (!connected) return <SignInPrompt />

  const registered = !!devStatus
  const verified = !!devStatus?.verified
  const campaignCount = Number(devStatus?.campaigns ?? 0)
  const reached = Number(devStatus?.deliveries ?? 0)

  const steps = [
    { title: 'Create your developer account', text: 'Free, one click.', done: registered, href: '/account', cta: 'Set up' },
    { title: 'Get verified', text: 'A one-time security deposit that keeps inboxes spam-free.', done: verified, href: '/account', cta: 'Verify' },
    { title: 'Publish your first app', text: 'Add a name, icon and a short description.', done: apps.length > 0, href: '/apps/new', cta: 'Create app' },
    { title: 'Launch your first campaign', text: 'Choose who should get your app.', done: campaignCount > 0, href: '/campaigns/create', cta: 'Start' },
  ]
  const doneCount = steps.filter(s => s.done).length
  const nextIdx = steps.findIndex(s => !s.done)

  return (
    <div className="space-y-8">
      <PageHeader
        title={`Welcome${name ? `, ${name}` : ''}`}
        subtitle="Here's how your apps are doing."
        action={
          <Link href="/apps/new">
            <Button><Plus className="w-4 h-4" /> Create app</Button>
          </Link>
        }
      />

      {!loading && doneCount < steps.length && (
        <section className="glass overflow-hidden">
          <div className="p-5 sm:p-6 flex items-center justify-between gap-4 border-b border-dev-border">
            <div className="flex items-center gap-3">
              <span className="w-10 h-10 rounded-xl bg-dev-lime text-dev-ink flex items-center justify-center">
                <Sparkles className="w-5 h-5" />
              </span>
              <div>
                <h2 className="font-semibold text-dev-text">Get started</h2>
                <p className="text-sm text-dev-muted">{doneCount} of {steps.length} steps done</p>
              </div>
            </div>
            <div className="hidden sm:block w-40 h-2 rounded-full bg-dev-surface2 overflow-hidden">
              <div className="h-full bg-dev-lime rounded-full" style={{ width: `${(doneCount / steps.length) * 100}%` }} />
            </div>
          </div>
          <ol className="divide-y divide-dev-border">
            {steps.map((s, i) => (
              <li key={s.title} className="flex items-center gap-4 px-5 sm:px-6 py-4">
                <span className={`w-7 h-7 rounded-full flex items-center justify-center text-xs font-semibold flex-shrink-0 ${
                  s.done ? 'bg-dev-lime text-dev-ink' : i === nextIdx ? 'border-2 border-yellow-400 text-yellow-400' : 'border border-dev-border text-dev-faint'
                }`}>
                  {s.done ? <Check className="w-4 h-4" /> : i + 1}
                </span>
                <div className="flex-1 min-w-0">
                  <p className={`text-sm font-medium ${s.done ? 'text-dev-muted line-through' : 'text-dev-text'}`}>{s.title}</p>
                  {!s.done && <p className="text-xs text-dev-muted mt-0.5">{s.text}</p>}
                </div>
                {!s.done && i === nextIdx && (
                  <Link href={s.href}><Button size="sm">{s.cta}</Button></Link>
                )}
              </li>
            ))}
          </ol>
        </section>
      )}

      <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
        <StatCard label="Apps" value={loading ? '—' : apps.length} icon={AppWindow} />
        <StatCard label="Campaigns" value={loading ? '—' : campaignCount} icon={Megaphone} />
        <StatCard
          label="People reached"
          value={loading ? '—' : reached.toLocaleString()}
          icon={Users}
          accent
          tooltip="How many times your apps have been delivered to someone's inbox."
        />
      </div>

      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-lg font-semibold">Your apps</h2>
          <Link href="/apps" className="text-sm font-medium text-yellow-400 hover:underline">See all</Link>
        </div>
        <AppsTable apps={apps.slice(0, 5)} loading={loading} />
      </section>

      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-lg font-semibold">Recent activity</h2>
          <Link href="/campaigns" className="text-sm font-medium text-yellow-400 hover:underline">Campaigns</Link>
        </div>
        <div className="glass overflow-hidden">
          {loading ? (
            <p className="p-8 text-center text-sm text-dev-muted">Loading…</p>
          ) : events.length === 0 ? (
            <p className="p-8 text-center text-sm text-dev-muted">
              Nothing yet. Activity from your campaigns will show up here.
            </p>
          ) : (
            <ul className="divide-y divide-dev-border">
              {events.map((e, i) => {
                const type = e.eventType ?? e.event_type
                const id = e.campaignId ?? e.campaign_id
                return (
                  <li key={i}>
                    <Link
                      href={id ? `/campaigns/${id}` : '/campaigns'}
                      className="flex items-center gap-4 px-5 py-4 hover:bg-dev-surface2 transition-colors"
                    >
                      <span className="w-9 h-9 rounded-full bg-dev-surface2 flex items-center justify-center flex-shrink-0">
                        <Megaphone className="w-4 h-4 text-yellow-400" />
                      </span>
                      <div className="flex-1 min-w-0">
                        <p className="text-sm font-medium text-dev-text">{EVENT_TEXT[type] ?? 'Campaign update'}</p>
                        <p className="text-xs text-dev-muted">{e.category ?? 'Campaign'}{e.timestamp ? ` · ${timeAgo(e.timestamp)}` : ''}</p>
                      </div>
                      <ChevronRight className="w-4 h-4 text-dev-faint" />
                    </Link>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </section>
    </div>
  )
}
