'use client'

import { useEffect, useState, type ReactNode } from 'react'
import Link from 'next/link'
import { useRouter, useSearchParams } from 'next/navigation'
import { ArrowLeft, Check, ChevronDown, Globe2, PartyPopper, Plus, Send } from 'lucide-react'
import { useWalletStore } from '../store/walletStore'
import Button from '../components/ui/Button'
import PageHeader from '../components/ui/PageHeader'
import VerifiedNotice from '../components/VerifiedNotice'
import { AppIcon } from '../components/apps/AppsTable'
import { fetchManifests } from '../lib/manifestApi'
import { APP_CATEGORIES, REGIONS, categoryLabel } from '../constants'

const REACH_PRESETS = [100, 1000, 10000]
const DURATIONS = [7, 14, 30, 90]

function Section({ n, title, subtitle, children }: { n: number; title: string; subtitle?: string; children: ReactNode }) {
  return (
    <section className="glass p-5 sm:p-6">
      <div className="flex gap-3 mb-5">
        <span className="w-7 h-7 rounded-full bg-dev-surface2 border border-dev-border text-sm font-semibold text-dev-muted flex items-center justify-center flex-shrink-0">{n}</span>
        <div>
          <h2 className="text-base font-semibold text-dev-text">{title}</h2>
          {subtitle && <p className="text-sm text-dev-muted mt-0.5">{subtitle}</p>}
        </div>
      </div>
      {children}
    </section>
  )
}

function Chip({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" onClick={onClick}
      className={`inline-flex items-center gap-1.5 text-sm px-4 py-2 rounded-full border transition-colors ${
        on ? 'bg-yellow-400/10 border-yellow-400 text-yellow-400 font-medium'
          : 'border-dev-border text-dev-muted hover:text-dev-text hover:bg-dev-surface2'
      }`}>
      {on && <Check className="w-3.5 h-3.5" />}{children}
    </button>
  )
}

export default function CreateCampaign() {
  const { signer, provider, address } = useWalletStore()
  const router = useRouter()
  const searchParams = useSearchParams()
  // Preselected when coming from an app page or right after creating an app.
  const prefillManifestHash = searchParams.get('manifestHash') ?? ''

  const [apps, setApps] = useState<any[]>([])
  const [appsLoading, setAppsLoading] = useState(true)

  const emptyForm = {
    manifestHash: prefillManifestHash,
    durationDays: 30,
    maxDeliveries: 1000,
    regionCodes: [] as number[],
    categoryHistory: [] as string[],
    rizBalanceMin: '',
    walletAgeMin: '',
  }
  const [form, setForm] = useState(emptyForm)
  const [showFilters, setShowFilters] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [result, setResult] = useState<{ campaignId: string } | null>(null)

  useEffect(() => {
    // Reset on account change so nothing from another account gets submitted.
    setApps([])
    setAppsLoading(true)
    setForm(prev => ({ ...prev, manifestHash: prefillManifestHash }))
    async function load() {
      if (!provider || !address) return
      try {
        const list = await provider.apps.list(address)
        const manifests = await fetchManifests(list.map((a: any) => a.metadataUri))
        setApps(list.map((a: any) => ({ ...a, manifest: manifests[a.metadataUri] ?? null })))
      } catch {}
      setAppsLoading(false)
    }
    load()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [provider, address])

  const update = (key: keyof typeof emptyForm, value: any) =>
    setForm(prev => ({ ...prev, [key]: value }))

  const toggle = (key: 'regionCodes' | 'categoryHistory', v: any) =>
    setForm(prev => ({
      ...prev,
      [key]: (prev[key] as any[]).includes(v)
        ? (prev[key] as any[]).filter(x => x !== v)
        : [...(prev[key] as any[]), v],
    }))

  const handleCreate = async () => {
    if (!signer || !form.manifestHash) return
    setLoading(true)
    setError(null)
    try {
      const res = await signer.campaigns.create({
        manifestHash: form.manifestHash,
        durationDays: form.durationDays,
        maxDeliveries: form.maxDeliveries,
        targeting: {
          regionCodes: form.regionCodes.length ? form.regionCodes : undefined,
          categoryHistory: form.categoryHistory.length ? form.categoryHistory as any : undefined,
          rizBalanceMin: form.rizBalanceMin ? form.rizBalanceMin : undefined,
          walletAgeMin: form.walletAgeMin ? Number(form.walletAgeMin) : undefined,
        },
      })
      setResult({ campaignId: res.campaignId })
    } catch (err: any) {
      setError(err.message ?? "Couldn't launch your campaign. Please try again.")
    } finally {
      setLoading(false)
    }
  }

  const selectedApp = apps.find(a => a.manifestHash === form.manifestHash)

  if (result) {
    return (
      <div className="max-w-lg mx-auto glass p-8 sm:p-10 text-center mt-6">
        <span className="mx-auto w-14 h-14 rounded-2xl bg-dev-lime text-dev-ink flex items-center justify-center mb-5">
          <PartyPopper className="w-7 h-7" />
        </span>
        <h2 className="text-2xl font-semibold">Your campaign is live</h2>
        <p className="text-dev-muted text-sm mt-2 mb-7">
          {selectedApp?.manifest?.name ?? 'Your app'} is ready to go. Send it now to everyone who matches your audience.
        </p>
        <div className="flex flex-col sm:flex-row gap-3">
          <Button variant="secondary" fullWidth onClick={() => router.push('/campaigns')}>View campaigns</Button>
          <Button fullWidth onClick={() => router.push(`/campaigns/${result.campaignId}/deliver`)}>
            <Send className="w-4 h-4" /> Send it now
          </Button>
        </div>
      </div>
    )
  }

  const audience = [
    form.regionCodes.length
      ? REGIONS.filter(r => form.regionCodes.includes(r.code)).map(r => r.name).join(', ')
      : 'Everywhere',
    form.categoryHistory.length ? `into ${form.categoryHistory.map(categoryLabel).join(', ')}` : null,
    form.rizBalanceMin ? `holding ${form.rizBalanceMin}+ RIZ` : null,
    form.walletAgeMin ? `accounts ${form.walletAgeMin}+ days old` : null,
  ].filter(Boolean).join(' · ')

  return (
    <div className="space-y-6">
      <PageHeader
        back={
          <Link href="/campaigns" className="inline-flex items-center gap-1.5 text-sm text-dev-muted hover:text-dev-text w-fit">
            <ArrowLeft className="w-4 h-4" /> Campaigns
          </Link>
        }
        title="New campaign"
        subtitle="Send your app straight to people's inboxes. They earn RIZ for trying it."
      />
      <VerifiedNotice />

      <div className="grid grid-cols-1 lg:grid-cols-[1fr_320px] gap-6 items-start">
        <div className="space-y-6 min-w-0">
          <Section n={1} title="Choose an app">
            {appsLoading ? (
              <p className="text-sm text-dev-muted">Loading your apps…</p>
            ) : (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                {apps.map(app => {
                  const on = app.manifestHash === form.manifestHash
                  return (
                    <button key={app.manifestHash} type="button"
                      onClick={() => update('manifestHash', app.manifestHash)}
                      className={`flex items-center gap-3 p-3 rounded-2xl border text-left transition-colors ${
                        on ? 'border-yellow-400 bg-yellow-400/5 ring-1 ring-yellow-400' : 'border-dev-border hover:bg-dev-surface2'
                      }`}>
                      <AppIcon src={app.manifest?.media?.icon} size={44} />
                      <span className="min-w-0 flex-1">
                        <span className="block font-medium text-dev-text truncate">{app.manifest?.name ?? 'Untitled app'}</span>
                        <span className="block text-xs text-dev-muted">{categoryLabel(app.category)}</span>
                      </span>
                      {on && <Check className="w-5 h-5 text-yellow-400 flex-shrink-0" />}
                    </button>
                  )
                })}
                <Link href="/apps/new?next=/campaigns/create"
                  className="flex items-center gap-3 p-3 rounded-2xl border-2 border-dashed border-dev-border hover:border-yellow-400 text-dev-muted hover:text-dev-text transition-colors">
                  <span className="w-11 h-11 rounded-xl bg-dev-surface2 flex items-center justify-center"><Plus className="w-5 h-5" /></span>
                  <span className="text-sm font-medium">Create a new app</span>
                </Link>
              </div>
            )}
          </Section>

          <Section n={2} title="Who should get it" subtitle="Leave it as is to reach everyone.">
            <p className="text-sm font-medium text-dev-text mb-2">Where</p>
            <div className="flex flex-wrap gap-2 mb-6">
              <Chip on={form.regionCodes.length === 0} onClick={() => update('regionCodes', [])}>
                <Globe2 className="w-3.5 h-3.5" /> Everywhere
              </Chip>
              {REGIONS.map(r => (
                <Chip key={r.code} on={form.regionCodes.includes(r.code)} onClick={() => toggle('regionCodes', r.code)}>
                  {r.name}
                </Chip>
              ))}
            </div>

            <p className="text-sm font-medium text-dev-text mb-2">People who like</p>
            <div className="flex flex-wrap gap-2">
              {APP_CATEGORIES.map(cat => (
                <Chip key={cat} on={form.categoryHistory.includes(cat)} onClick={() => toggle('categoryHistory', cat)}>
                  {categoryLabel(cat)}
                </Chip>
              ))}
            </div>

            <button type="button" onClick={() => setShowFilters(s => !s)}
              className="mt-6 inline-flex items-center gap-1 text-sm font-medium text-yellow-400 hover:underline">
              More filters <ChevronDown className={`w-4 h-4 transition-transform ${showFilters ? 'rotate-180' : ''}`} />
            </button>
            {showFilters && (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 mt-4">
                <label className="block">
                  <span className="text-sm font-medium text-dev-text">Only people holding at least</span>
                  <div className="relative mt-1.5">
                    <input type="number" min={0} value={form.rizBalanceMin}
                      onChange={e => update('rizBalanceMin', e.target.value)} placeholder="Any amount" className="field pr-14" />
                    <span className="absolute right-4 top-1/2 -translate-y-1/2 text-sm text-dev-faint">RIZ</span>
                  </div>
                </label>
                <label className="block">
                  <span className="text-sm font-medium text-dev-text">Only accounts at least</span>
                  <div className="relative mt-1.5">
                    <input type="number" min={0} value={form.walletAgeMin}
                      onChange={e => update('walletAgeMin', e.target.value)} placeholder="Any age" className="field pr-16" />
                    <span className="absolute right-4 top-1/2 -translate-y-1/2 text-sm text-dev-faint">days old</span>
                  </div>
                </label>
              </div>
            )}
          </Section>

          <Section n={3} title="Reach and schedule">
            <p className="text-sm font-medium text-dev-text mb-2">Reach up to</p>
            <div className="flex flex-wrap items-center gap-2 mb-6">
              {REACH_PRESETS.map(n => (
                <Chip key={n} on={form.maxDeliveries === n} onClick={() => update('maxDeliveries', n)}>
                  {n.toLocaleString()} people
                </Chip>
              ))}
              <input type="number" min={1} value={form.maxDeliveries}
                onChange={e => update('maxDeliveries', Math.max(1, Number(e.target.value)))}
                className="field w-36 rounded-full" aria-label="Custom reach" />
            </div>

            <p className="text-sm font-medium text-dev-text mb-2">Run for</p>
            <div className="flex flex-wrap gap-2">
              {DURATIONS.map(d => (
                <Chip key={d} on={form.durationDays === d} onClick={() => update('durationDays', d)}>
                  {d} days
                </Chip>
              ))}
            </div>
          </Section>

          {error && (
            <div className="rounded-2xl p-4 bg-red-500/10 border border-red-500/30 text-red-700 dark:text-red-400 text-sm">
              {error}
            </div>
          )}
        </div>

        <aside className="glass p-5 lg:sticky lg:top-24 space-y-4">
          <h2 className="font-semibold">Summary</h2>
          <div className="flex items-center gap-3">
            <AppIcon src={selectedApp?.manifest?.media?.icon} size={44} />
            <div className="min-w-0">
              <p className="text-sm font-medium truncate">{selectedApp?.manifest?.name ?? 'No app chosen'}</p>
              <p className="text-xs text-dev-muted">{selectedApp ? categoryLabel(selectedApp.category) : 'Pick an app in step 1'}</p>
            </div>
          </div>
          <dl className="text-sm space-y-3 border-t border-dev-border pt-4">
            <div><dt className="text-dev-muted">Audience</dt><dd className="text-dev-text mt-0.5">{audience}</dd></div>
            <div><dt className="text-dev-muted">Reach</dt><dd className="text-dev-text mt-0.5">Up to {form.maxDeliveries.toLocaleString()} people</dd></div>
            <div><dt className="text-dev-muted">Runs for</dt><dd className="text-dev-text mt-0.5">{form.durationDays} days</dd></div>
          </dl>
          <Button fullWidth loading={loading} disabled={!form.manifestHash || loading} onClick={handleCreate}>
            {loading ? 'Launching…' : 'Launch campaign'}
          </Button>
          <p className="text-xs text-dev-faint text-center">You'll approve it in your wallet.</p>
        </aside>
      </div>
    </div>
  )
}
