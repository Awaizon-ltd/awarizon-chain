'use client'

import { useEffect, useState, useCallback } from 'react'
import Link from 'next/link'
import { useParams } from 'next/navigation'
import {
  ArrowLeft, Search, Send, Users, CheckCircle2,
  AlertTriangle, Wallet, Zap,
} from 'lucide-react'
import { useWalletStore } from '../store/walletStore'
import Button from '../components/ui/Button'
import StatCard from '../components/ui/StatCard'
import { fetchManifests, type AppManifestData } from '../lib/manifestApi'
import { CATEGORY_CODE, INDEXER_ENDPOINT } from '../constants'
import type { CampaignTargeting } from 'awarizon.js'

interface MatchWallet {
  address: string
  walletAgeDays: number
  activityCount: number
  categoryHistory: number[]
  regionCode: number
}

interface TargetingSummary {
  totalIndexed: number
  matched: number
  alreadyDelivered: number
  remaining: number
  matchRate: number
}

interface DeliverProgress {
  total: number
  done: number
  succeeded: number
  failed: { address: string; error: string }[]
}

function targetingParams(targeting: CampaignTargeting, campaignId: string) {
  const params = new URLSearchParams({ campaign_id: campaignId })
  if (targeting.walletAgeMin != null) params.set('min_age', String(targeting.walletAgeMin))
  if (targeting.activityMin != null) params.set('min_activity', String(targeting.activityMin))
  if (targeting.categoryHistory.length) {
    const codes = targeting.categoryHistory
      .map(name => CATEGORY_CODE[name])
      .filter((c): c is number => c != null)
    if (codes.length) params.set('categories', codes.join(','))
  }
  if (targeting.regionCodes.length) {
    params.set('regions', targeting.regionCodes.join(','))
  }
  return params
}

export default function DeliverCampaign() {
  const params = useParams<{ campaignId: string }>()
  const campaignId = params?.campaignId
  const { provider, signer, address } = useWalletStore()

  const [campaign, setCampaign] = useState<any>(null)
  const [targeting, setTargeting] = useState<CampaignTargeting | null>(null)
  const [manifest, setManifest] = useState<AppManifestData | null>(null)
  const [devBalance, setDevBalance] = useState<string | null>(null)
  const [summary, setSummary] = useState<TargetingSummary | null>(null)
  const [wallets, setWallets] = useState<MatchWallet[]>([])
  const [selected, setSelected] = useState<Set<string>>(new Set())
  const [loading, setLoading] = useState(true)
  const [matchLoading, setMatchLoading] = useState(true)
  const [progress, setProgress] = useState<DeliverProgress | null>(null)
  const [isTriggering, setIsTriggering] = useState(false)
  const [deliveryTriggered, setDeliveryTriggered] = useState(false)

  const loadCampaign = useCallback(async () => {
    if (!provider || !campaignId) return
    setLoading(true)
    try {
      const [c, t] = await Promise.all([
        provider.campaigns.get(campaignId),
        provider.campaigns.targeting(campaignId),
      ])
      setCampaign(c)
      setTargeting(t)
      if (c) {
        const [app, balance] = await Promise.all([
          provider.apps.get(c.manifestHash),
          provider.wallet.balance(c.developer),
        ])
        if (app) {
          const byUri = await fetchManifests([app.metadataUri])
          setManifest(byUri[app.metadataUri] ?? null)
        }
        setDevBalance(balance.free)
      }
    } catch (err) {
      console.error('Deliver page load error:', err)
    }
    setLoading(false)
  }, [provider, campaignId])

  useEffect(() => { loadCampaign() }, [loadCampaign])

  const loadMatching = useCallback(async () => {
    if (!campaignId || !targeting) return
    setMatchLoading(true)
    try {
      const qp = targetingParams(targeting, campaignId)
      const [summaryRes, matchRes] = await Promise.all([
        fetch(`${INDEXER_ENDPOINT}/targeting/summary?${qp}`).then(r => r.json()),
        fetch(`${INDEXER_ENDPOINT}/targeting/match?${qp}&limit=500`).then(r => r.json()),
      ])
      setSummary(summaryRes)
      const list: MatchWallet[] = matchRes?.wallets ?? []
      setWallets(list)
      setSelected(new Set(list.map(w => w.address)))
    } catch (err) {
      console.error('Matching wallets load error:', err)
    }
    setMatchLoading(false)
  }, [campaignId, targeting])

  useEffect(() => { loadMatching() }, [loadMatching])

  const toggleSelected = (addr: string) => {
    setSelected(prev => {
      const next = new Set(prev)
      if (next.has(addr)) next.delete(addr)
      else next.add(addr)
      return next
    })
  }

  const deliverToWallets = async (targets: string[]) => {
    if (!signer || !campaignId || !targets.length) return
    setProgress({ total: targets.length, done: 0, succeeded: 0, failed: [] })
    for (const wallet of targets) {
      try {
        // The chain derives the record id from (campaign, wallet), so a
        // wallet can't be delivered the same campaign twice.
        await signer.campaigns.deliver({ campaignId, wallet })
        setProgress(p => p && { ...p, done: p.done + 1, succeeded: p.succeeded + 1 })
      } catch (err: any) {
        setProgress(p => p && {
          ...p, done: p.done + 1,
          failed: [...p.failed, { address: wallet, error: err.message ?? 'Failed' }],
        })
      }
    }
    await Promise.all([loadCampaign(), loadMatching()])
  }

  const handleTriggerDelivery = async () => {
    if (!signer || !campaignId) return
    setIsTriggering(true)
    try {
      await signer.campaigns.triggerDelivery(campaignId)
      setDeliveryTriggered(true)
      await loadCampaign()
    } catch (err: any) {
      console.error('Trigger delivery failed:', err)
    }
    setIsTriggering(false)
  }

  const hasUnmatchableCriteria = Boolean(
    targeting?.rizBalanceMin || targeting?.rizBalanceMax || targeting?.customLogicHash
  )

  if (loading) {
    return (
      <div className="glass rounded-xl p-12 text-center text-dev-muted">
        Loading campaign...
      </div>
    )
  }

  if (!campaign) {
    return (
      <div className="glass rounded-xl p-12 text-center">
        <Search className="w-12 h-12 mx-auto mb-4 text-dev-faint" />
        <h2 className="font-bold text-lg mb-2">Campaign not found</h2>
        <Link href="/campaigns"><Button>Back to Campaigns</Button></Link>
      </div>
    )
  }

  const selectedList = wallets.filter(w => selected.has(w.address)).map(w => w.address)
  const allAddresses = wallets.map(w => w.address)
  const isDelivering = progress != null && progress.done < progress.total

  return (
    <div className="space-y-6">

      <Link
        href={`/campaigns/${campaignId}`}
        className="inline-flex items-center gap-1.5 text-sm text-dev-muted hover:text-dev-text"
      >
        <ArrowLeft className="w-4 h-4" /> Back to campaign
      </Link>

      <div>
        <h1 className="text-[28px] leading-tight font-semibold">
          Send {manifest?.name ?? 'your app'} to people
        </h1>
        <p className="text-sm text-dev-muted mt-1.5">
          Your app lands in the inbox of everyone who matches your campaign.
        </p>
      </div>

      <div className="glass rounded-xl p-6 text-center space-y-4">
        <div className="w-16 h-16 rounded-full bg-yellow-400/10 flex items-center
          justify-center mx-auto">
          <Zap className="w-8 h-8 text-yellow-400" />
        </div>

        <h2 className="text-xl font-semibold">Send to everyone who matches</h2>

        <p className="text-dev-muted text-sm max-w-md mx-auto">
          Approve once and your app is sent to all {summary?.matched ?? 0} people
          who match, automatically. Nothing else to do.
        </p>

        <div className="grid grid-cols-3 gap-4 max-w-sm mx-auto text-center">
          <div>
            <p className="text-[28px] leading-tight font-semibold text-yellow-400">
              {summary?.matched ?? 0}
            </p>
            <p className="text-xs text-dev-muted">People</p>
          </div>
          <div>
            <p className="text-[28px] leading-tight font-semibold">1</p>
            <p className="text-xs text-dev-muted">Approval needed</p>
          </div>
          <div>
            <p className="text-[28px] leading-tight font-semibold">~30s</p>
            <p className="text-xs text-dev-muted">To arrive</p>
          </div>
        </div>

        {deliveryTriggered ? (
          <div className="bg-green-500/10 border border-green-500/30 rounded-xl p-4">
            <CheckCircle2 className="w-6 h-6 text-emerald-600 dark:text-green-400 mx-auto mb-2" />
            <p className="text-emerald-600 dark:text-green-400 font-bold">On its way!</p>
            <p className="text-dev-muted text-sm mt-1">
              Your app is being sent to everyone who matches.
              Check back in a few minutes to see how many people it reached.
            </p>
          </div>
        ) : (
          <Button
            size="lg"
            disabled={!summary?.matched || isTriggering}
            loading={isTriggering}
            onClick={handleTriggerDelivery}
          >
            <Zap className="w-4 h-4" />
            Send to {summary?.matched ?? 0} people
          </Button>
        )}
      </div>

      {hasUnmatchableCriteria && (
        <div className="bg-yellow-500/10 border border-yellow-500/30
          rounded-xl p-4 flex gap-3">
          <AlertTriangle className="w-5 h-5 text-yellow-400 flex-shrink-0 mt-0.5" />
          <p className="text-sm text-dev-text">
            Heads up: the{' '}
            {(targeting?.rizBalanceMin || targeting?.rizBalanceMax) && 'RIZ balance filter'}
            {(targeting?.rizBalanceMin || targeting?.rizBalanceMax) && targeting?.customLogicHash && ' and '}
            {targeting?.customLogicHash && 'custom filter'}
            {' '}isn't applied to these counts yet. They're based on where people are,
            what they like and how long they've been around.
          </p>
        </div>
      )}

      <div className="grid grid-cols-2 lg:grid-cols-4 gap-4">
        <StatCard
          label="People who match"
          value={matchLoading ? '…' : summary?.matched ?? 0}
          icon={Users}
          accent
        />
        <StatCard
          label="Already received it"
          value={matchLoading ? '…' : summary?.alreadyDelivered ?? 0}
          icon={CheckCircle2}
        />
        <StatCard
          label="Reached so far"
          value={`${campaign.currentDeliveries?.toLocaleString() ?? 0} / ${campaign.maxDeliveries?.toLocaleString() ?? 0}`}
          icon={Send}
        />
        <StatCard
          label="Your balance"
          value={devBalance ?? '—'}
          icon={Wallet}
        />
      </div>

      <div className="glass rounded-xl p-5">
        <div className="flex flex-col sm:flex-row sm:items-center
          justify-between gap-4 mb-4">
          <div>
            <h2 className="font-semibold">Choose people yourself</h2>
            <p className="text-xs text-dev-faint mt-1">
              Optional — pick specific people instead of sending to everyone.
              Showing {wallets.length}{summary && summary.matched > wallets.length ? ` of ${summary.matched}` : ''}.
            </p>
          </div>
          <div className="flex gap-3 flex-shrink-0">
            <Button
              variant="secondary"
              size="sm"
              disabled={!selectedList.length || isDelivering}
              loading={isDelivering}
              onClick={() => deliverToWallets(selectedList)}
            >
              Send to selected ({selectedList.length})
            </Button>
            <Button
              size="sm"
              disabled={!allAddresses.length || isDelivering}
              loading={isDelivering}
              onClick={() => deliverToWallets(allAddresses)}
            >
              Send to all ({allAddresses.length})
            </Button>
          </div>
        </div>

        {progress && (
          <div className="bg-dev-surface2 rounded-xl p-4 mb-4 space-y-2">
            <div className="flex items-center justify-between text-sm">
              <span className="text-dev-text">
                {progress.done < progress.total
                  ? `Sending… ${progress.done}/${progress.total}`
                  : `Done! Sent to ${progress.succeeded} of ${progress.total}`}
              </span>
              {progress.failed.length > 0 && (
                <span className="text-red-600 dark:text-red-400 text-xs">
                  {progress.failed.length} failed
                </span>
              )}
            </div>
            <div className="bg-dev-surface rounded-full h-2 overflow-hidden">
              <div
                className="bg-yellow-400 h-full rounded-full transition-all"
                style={{ width: `${(progress.done / progress.total) * 100}%` }}
              />
            </div>
          </div>
        )}

        {matchLoading ? (
          <div className="text-center text-dev-muted text-sm py-8">
            Finding people who match…
          </div>
        ) : wallets.length === 0 ? (
          <div className="text-center text-dev-muted text-sm py-8">
            No one matches yet. People show up here once they opt in to
            receiving apps — this grows as more people join Awarizon.
          </div>
        ) : (
          <div className="border border-dev-border rounded-xl overflow-hidden">
            <div className="grid grid-cols-[auto,1fr,auto,auto] gap-4
              px-4 py-2 border-b border-dev-border text-xs text-dev-muted
              font-medium">
              <input
                type="checkbox"
                checked={selected.size === wallets.length}
                onChange={e => setSelected(
                  e.target.checked ? new Set(allAddresses) : new Set()
                )}
              />
              <span>Person</span>
              <span>Member for (days)</span>
              <span>Activity</span>
            </div>
            {wallets.map(w => (
              <label
                key={w.address}
                className="grid grid-cols-[auto,1fr,auto,auto] gap-4
                  px-4 py-2.5 border-b border-dev-border last:border-0
                  items-center text-sm hover:bg-dev-surface cursor-pointer"
              >
                <input
                  type="checkbox"
                  checked={selected.has(w.address)}
                  onChange={() => toggleSelected(w.address)}
                />
                <span className="font-mono text-xs text-dev-text truncate">
                  {w.address}
                </span>
                <span className="text-dev-muted text-xs">{w.walletAgeDays}</span>
                <span className="text-dev-muted text-xs">{w.activityCount}</span>
              </label>
            ))}
          </div>
        )}
      </div>

      {progress && progress.failed.length > 0 && (
        <div className="glass rounded-xl p-5">
          <h2 className="font-bold text-sm mb-3 text-red-600 dark:text-red-400">
            Couldn't send to
          </h2>
          <div className="space-y-1 text-xs">
            {progress.failed.map(f => (
              <p key={f.address} className="font-mono text-dev-muted">
                {f.address.slice(0, 20)}... — {f.error}
              </p>
            ))}
          </div>
        </div>
      )}
    </div>
  )
}
