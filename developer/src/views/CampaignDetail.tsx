'use client'

import { useEffect, useState } from 'react'
import Link from 'next/link'
import { useParams, useRouter } from 'next/navigation'
import { Search, Inbox, TrendingUp, Lock, Hourglass, Gift } from 'lucide-react'
import { formatAmount } from 'awarizon.js'
import { useWalletStore } from '../store/walletStore'
import Button from '../components/ui/Button'
import Badge from '../components/ui/Badge'
import StatCard from '../components/ui/StatCard'
import { INDEXER_ENDPOINT } from '../constants'

function statusVariant(status: string) {
  if (status === 'Active') return 'success'
  if (status === 'Expired') return 'warning'
  if (status === 'Terminated') return 'error'
  return 'default'
}

export default function CampaignDetail() {
  const params = useParams<{ campaignId: string }>()
  const campaignId = params?.campaignId
  const { provider, signer, address } = useWalletStore()
  const router = useRouter()

  const [campaign, setCampaign] = useState<any>(null)
  const [stats, setStats] = useState<any>(null)
  const [loading, setLoading] = useState(true)
  const [terminating, setTerminating] = useState(false)
  const [error, setError] = useState<string | null>(null)
  // Current block, to turn the campaign's end block into "in N days".
  const [currentBlock, setCurrentBlock] = useState<number | null>(null)
  // Engagement reward budget (planck), reserved on the developer's account.
  const [budget, setBudget] = useState<{ remaining: bigint; owed: bigint; sponsoredRemaining: bigint; sponsoredOwed: bigint } | null>(null)
  const [request, setRequest] = useState<bigint | null>(null)
  const [requestAmount, setRequestAmount] = useState('')
  const [requesting, setRequesting] = useState(false)
  const [fundAmount, setFundAmount] = useState('')
  const [funding, setFunding] = useState(false)
  const [attester, setAttester] = useState('')
  const [currentAttester, setCurrentAttester] = useState<string | null>(null)
  const [savingAttester, setSavingAttester] = useState(false)

  const loadRewards = async () => {
    if (!provider || !campaignId) return
    const q = provider.getApi().query.awarizonState as any
    try {
      const b = await q.campaignRewards(campaignId)
      setBudget({
        remaining: BigInt(b.remaining.toString()),
        owed: BigInt(b.owed.toString()),
        sponsoredRemaining: BigInt(b.sponsoredRemaining.toString()),
        sponsoredOwed: BigInt(b.sponsoredOwed.toString()),
      })
      const req = await q.sponsorshipRequests(campaignId)
      setRequest(req.isSome ? BigInt(req.unwrap().toString()) : null)
      if (address) {
        const a = await q.attesters(address)
        setCurrentAttester(a.isSome ? a.unwrap().toString() : null)
      }
    } catch {
      setBudget(null)
    }
  }

  useEffect(() => { loadRewards() }, [provider, campaignId, address])

  const handleFund = async () => {
    if (!signer || !campaignId || !fundAmount) return
    setFunding(true)
    setError(null)
    try {
      await signer.campaigns.fundRewards(campaignId, fundAmount)
      setFundAmount('')
      await loadRewards()
    } catch (err: any) {
      setError(err.message ?? "Couldn't add to the reward budget.")
    } finally {
      setFunding(false)
    }
  }

  const handleRequest = async () => {
    if (!signer || !campaignId || !requestAmount) return
    setRequesting(true)
    setError(null)
    try {
      await signer.campaigns.requestSponsorship(campaignId, requestAmount)
      setRequestAmount('')
      await loadRewards()
    } catch (err: any) {
      setError(err.message ?? "Couldn't send the request.")
    } finally {
      setRequesting(false)
    }
  }

  const handleAttester = async (value: string | null) => {
    if (!signer) return
    setSavingAttester(true)
    setError(null)
    try {
      await signer.campaigns.setAttester(value)
      setAttester('')
      await loadRewards()
    } catch (err: any) {
      setError(err.message ?? "Couldn't update the attester.")
    } finally {
      setSavingAttester(false)
    }
  }

  useEffect(() => {
    if (!provider) return
    ;(provider.getApi().query.system as any).number()
      .then((n: any) => setCurrentBlock(Number(n.toString())))
      .catch(() => {})
  }, [provider])

  useEffect(() => {
    async function load() {
      if (!provider || !campaignId) return
      setLoading(true)
      try {
        const [c, s] = await Promise.allSettled([
          provider.campaigns.get(campaignId),
          provider.campaigns.stats(campaignId),
        ])

        const campaignResult = c.status === 'fulfilled' ? c.value : null
        const statsResult = s.status === 'fulfilled' ? s.value : null

        if (c.status === 'rejected') {
          console.warn('Chain RPC failed for campaign', campaignId, c.reason)
        }
        if (s.status === 'rejected') {
          console.warn('Chain RPC failed for campaign stats', campaignId, s.reason)
        }

        if (campaignResult) {
          setCampaign(campaignResult)
          setStats(statsResult)
        } else if (address) {
          // Chain call failed or returned nothing — fall back to
          // whatever the indexer knows about this campaign so the page
          // still shows something instead of "Campaign not found".
          const res = await fetch(
            `${INDEXER_ENDPOINT}` +
            `/campaign-events?developer=${address}` +
            `&limit=50`
          ).then(r => r.json()).catch(() => null)

          const event = res?.events?.find(
            (e: any) => (e.campaignId ?? e.campaign_id) === campaignId
          )

          if (event) {
            setCampaign({
              campaignId,
              developer: event.developer,
              manifestHash: null,
              status: 'Active',
              createdAt: event.blockNumber,
              expiresAt: null,
              maxDeliveries: null,
              currentDeliveries: null,
              storageFeePaid: null,
            })
          }
        }
      } catch (err) {
        console.error('Campaign detail error:', err)
      }
      setLoading(false)
    }
    load()
  }, [provider, campaignId, address])

  const handleTerminate = async () => {
    if (!signer || !campaignId) return
    setTerminating(true)
    setError(null)
    try {
      await signer.campaigns.terminate(campaignId)
      router.push('/campaigns')
    } catch (err: any) {
      setError(err.message ?? "Couldn't end the campaign. Please try again.")
    } finally {
      setTerminating(false)
    }
  }

  if (loading) {
    return (
      <div className="glass rounded-xl p-12
        text-center text-dev-muted">
        Loading campaign...
      </div>
    )
  }

  if (!campaign) {
    return (
      <div className="glass rounded-xl p-12
        text-center">
        <Search className="w-12 h-12 mx-auto mb-4 text-dev-faint" />
        <h2 className="font-bold text-lg mb-2">
          Campaign not found
        </h2>
        <Button onClick={() => router.push('/campaigns')}>
          Back to Campaigns
        </Button>
      </div>
    )
  }

  return (
    <div className="space-y-6">

      <div className="flex flex-col sm:flex-row
        sm:items-center sm:justify-between gap-4">
        <div className="min-w-0">
          <div className="flex items-center gap-3 mb-1">
            <h1 className="text-[28px] leading-tight font-semibold">
              Campaign details
            </h1>
            <Badge
              label={campaign.status ?? 'Active'}
              variant={statusVariant(campaign.status ?? 'Active')}
            />
          </div>
          <p className="text-sm text-dev-muted">
            Track how many people your app has reached.
          </p>
        </div>
        {campaign.status === 'Active' && (
          <div className="flex gap-3 flex-shrink-0">
            <Link href={`/campaigns/${campaign.campaignId}/deliver`}>
              <Button fullWidth className="sm:w-auto">
                Send to people
              </Button>
            </Link>
            <Button
              variant="danger"
              loading={terminating}
              onClick={handleTerminate}
              fullWidth
              className="sm:w-auto"
            >
              End campaign
            </Button>
          </div>
        )}
      </div>

      <div className="grid grid-cols-2 lg:grid-cols-4 gap-4">
        <StatCard
          label="People reached"
          value={`${campaign.currentDeliveries?.toLocaleString() ?? 0} / ${campaign.maxDeliveries?.toLocaleString() ?? 0}`}
          icon={Inbox}
        />
        <StatCard
          label="Progress"
          value={`${stats?.percentage ?? 0}%`}
          icon={TrendingUp}
          accent
        />
        <StatCard
          label="Listing fee paid"
          tooltip="Paid up front for the campaign's duration. 20% is burned; it isn't refunded."
          value={campaign.storageFeePaid}
          icon={Lock}
        />
        <StatCard
          label="Ends"
          value={campaign.expiresAt && currentBlock !== null
            ? (campaign.expiresAt <= currentBlock ? 'Ended' : `In ${Math.max(1, Math.round(((campaign.expiresAt - currentBlock) * 3) / 86400))} days`)
            : '—'}
          icon={Hourglass}
        />
      </div>

      <div className="glass rounded-xl p-5 space-y-4">
        <div className="flex items-start gap-3">
          <Gift className="w-5 h-5 mt-0.5 text-dev-muted flex-shrink-0" />
          <div>
            <h2 className="font-semibold">Reward budget</h2>
            <p className="text-sm text-dev-muted mt-0.5">
              Rewards are paid from this budget when your backend attests that someone
              really used your app. Anything not handed out is returned when the campaign ends.
            </p>
          </div>
        </div>
        <div className="grid grid-cols-2 gap-4 text-sm">
          <div>
            <div className="text-dev-muted">Available</div>
            <div className="font-semibold tabular-nums">{budget ? formatAmount(budget.remaining) : '—'}</div>
          </div>
          <div>
            <div className="text-dev-muted">Earned, not yet claimed</div>
            <div className="font-semibold tabular-nums">{budget ? formatAmount(budget.owed) : '—'}</div>
          </div>
        </div>
        <div className="grid grid-cols-2 gap-4 text-sm">
          <div>
            <div className="text-dev-muted">Awarizon assistance available</div>
            <div className="font-semibold tabular-nums">{budget ? formatAmount(budget.sponsoredRemaining) : '—'}</div>
          </div>
          <div>
            <div className="text-dev-muted">Assistance earned, not yet claimed</div>
            <div className="font-semibold tabular-nums">{budget ? formatAmount(budget.sponsoredOwed) : '—'}</div>
          </div>
        </div>
        {campaign.status === 'Active' && (
          <div className="space-y-2">
            <p className="text-sm text-dev-muted">
              Can&apos;t cover rewards for a large campaign? Ask for help from the Awarizon engagement pool.
              Approved assistance is used before your own budget.
              {request !== null && <> Pending request: <strong className="text-dev-text">{formatAmount(request)}</strong>.</>}
            </p>
            <div className="flex flex-col sm:flex-row gap-3">
              <input
                value={requestAmount}
                onChange={e => setRequestAmount(e.target.value)}
                inputMode="decimal"
                placeholder="Assistance in RIZ (max 1,000,000)"
                aria-label="Assistance to request, in RIZ"
                className="flex-1 rounded-lg border border-dev-border bg-transparent px-3 py-2 text-sm"
              />
              <Button variant="secondary" loading={requesting} onClick={handleRequest} disabled={!requestAmount}>
                Request assistance
              </Button>
            </div>
          </div>
        )}
        {campaign.status === 'Active' && (
          <div className="flex flex-col sm:flex-row gap-3">
            <input
              value={fundAmount}
              onChange={e => setFundAmount(e.target.value)}
              inputMode="decimal"
              placeholder="Amount in RIZ"
              aria-label="Amount in RIZ to add to the reward budget"
              className="flex-1 rounded-lg border border-dev-border bg-transparent px-3 py-2 text-sm"
            />
            <Button loading={funding} onClick={handleFund} disabled={!fundAmount}>
              Add to budget
            </Button>
          </div>
        )}
        <div className="border-t border-dev-border pt-4 space-y-2">
          <div className="text-sm">
            <span className="text-dev-muted">Attester (your app backend's key): </span>
            <span className="font-mono break-all">{currentAttester ?? 'none, only your developer account can attest'}</span>
          </div>
          <div className="flex flex-col sm:flex-row gap-3">
            <input
              value={attester}
              onChange={e => setAttester(e.target.value)}
              placeholder="Attester address"
              aria-label="Attester address"
              className="flex-1 rounded-lg border border-dev-border bg-transparent px-3 py-2 text-sm font-mono"
            />
            <Button variant="secondary" loading={savingAttester} disabled={!attester}
              onClick={() => handleAttester(attester.trim())}>
              Set attester
            </Button>
            {currentAttester && (
              <Button variant="danger" loading={savingAttester} onClick={() => handleAttester(null)}>
                Remove
              </Button>
            )}
          </div>
        </div>
      </div>

      <div className="glass rounded-xl p-5 flex items-center justify-between gap-4">
        <div>
          <h2 className="font-semibold">App in this campaign</h2>
          <p className="text-sm text-dev-muted mt-0.5">See the app's listing and its other campaigns.</p>
        </div>
        <Link href={`/apps/${campaign.manifestHash}`}>
          <Button variant="secondary" size="sm">Open app</Button>
        </Link>
      </div>

      {error && (
        <div className="bg-red-500/10 border
          border-red-500/30 rounded-xl p-4
          text-red-600 dark:text-red-400 text-sm">
          {error}
        </div>
      )}
    </div>
  )
}
