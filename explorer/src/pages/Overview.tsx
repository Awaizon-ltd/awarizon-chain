import { useEffect, useState } from 'react'
import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import {
  ResponsiveContainer, BarChart, Bar, XAxis, YAxis, Tooltip, CartesianGrid,
} from 'recharts'
import {
  Coins, RefreshCw, Activity, Send, Copy, Check, ArrowRight,
  ShieldCheck, Inbox, Wallet, Megaphone, Info,
} from 'lucide-react'
import {
  useNetworkStats,
  useAccountCount,
  useValidatorCount,
  useValidatorStakeTotal,
  useLiveChainData,
  useIndexerStats,
  useIndexerLiveBlocks,
  useRecentTransfers,
  calcEpochCountdown,
  timeAgo,
} from '../api/queries'
import type { IndexerBlock, RecentTransfer } from '../api/indexer'
import { TxTypeBadge } from '../components/ui/TxTypeBadge'
import { SearchField } from '../components/layout/Header'
import { useTheme } from '../hooks/useTheme'
import { getClient } from '../api/client'
import { formatRizAmount, formatRizAmountStr } from '../lib/formatRiz'
import { AWARIZON_CHAIN } from '../lib/chainMeta'

// Blocks per network cycle ("epoch") — mirrors calcEpochCountdown in api/queries.ts.
const CYCLE_BLOCKS = 28800
const DASH = '—'

function short(hash: string, head = 12): string {
  if (!hash || hash.length <= head + 1) return hash
  return `${hash.slice(0, head)}…`
}

/* ── Small pieces ────────────────────────────────────────────────── */

function Hint({ text }: { text: string }) {
  return (
    <span className="group relative inline-flex">
      <Info size={13} className="text-awz-muted/60 cursor-help" />
      <span className="absolute bottom-6 left-1/2 -translate-x-1/2 w-56 bg-awz-surface border border-awz-border rounded-lg px-3 py-2 text-xs font-normal text-awz-text leading-snug opacity-0 group-hover:opacity-100 transition-opacity pointer-events-none z-30 shadow-xl">
        {text}
      </span>
    </span>
  )
}

function CopyIcon({ value }: { value: string }) {
  const [copied, setCopied] = useState(false)
  return (
    <button
      onClick={async (e) => {
        e.preventDefault()
        await navigator.clipboard.writeText(value)
        setCopied(true)
        setTimeout(() => setCopied(false), 1500)
      }}
      className="text-awz-muted hover:text-awz-gold transition-colors flex-shrink-0"
      title={copied ? 'Copied' : 'Copy'}
      aria-label="Copy transaction ID"
    >
      {copied ? <Check size={14} /> : <Copy size={14} />}
    </button>
  )
}

function Card({ children, className = '' }: { children: ReactNode; className?: string }) {
  return (
    <div className={`bg-awz-surface border border-awz-border rounded-2xl ${className}`}>
      {children}
    </div>
  )
}

/* Big headline number with an inset box of supporting numbers. */
function StatCard({ title, hint, value, unit, extra, children }: {
  title: string; hint?: string; value: ReactNode; unit?: string; extra?: ReactNode; children: ReactNode
}) {
  return (
    <Card className="p-5 flex flex-col gap-4">
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between gap-2">
          <span className="flex items-center gap-1.5 text-sm text-awz-muted font-medium">
            {title}
            {hint && <Hint text={hint} />}
          </span>
          {extra}
        </div>
        <div className="text-2xl font-bold text-awz-text leading-tight break-all">
          {value}
          {unit && <span className="text-sm font-medium text-awz-muted ml-1.5">{unit}</span>}
        </div>
      </div>
      <div className="bg-awz-raised border border-awz-border/70 rounded-xl px-4 py-1 flex-1 flex flex-col divide-y divide-awz-border/70">
        {children}
      </div>
    </Card>
  )
}

function SubStat({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="py-3 flex flex-col gap-1">
      <span className="flex items-center gap-1.5 text-sm text-awz-muted">
        {label}
        {hint && <Hint text={hint} />}
      </span>
      <span className="text-base font-semibold text-awz-text">{children}</span>
    </div>
  )
}

function SubStatPair({ children }: { children: ReactNode }) {
  return <div className="grid grid-cols-2 gap-4">{children}</div>
}

function EmptyRow({ text }: { text: string }) {
  return <div className="px-5 py-14 text-center text-sm text-awz-muted">{text}</div>
}

/* ── Latest activity (tabbed) ────────────────────────────────────── */

function TransactionsTable({ transfers }: { transfers: RecentTransfer[] }) {
  if (transfers.length === 0) {
    return <EmptyRow text="No transactions yet. New ones will appear here as they happen." />
  }
  return (
    <table className="w-full min-w-[520px] border-collapse">
      <thead>
        <tr className="border-b border-awz-border text-left text-sm text-awz-muted">
          <th className="px-5 py-3 font-semibold">Transaction</th>
          <th className="px-3 py-3 font-semibold">Time</th>
          <th className="px-3 py-3 font-semibold">Block</th>
          <th className="px-5 py-3 font-semibold">Type</th>
        </tr>
      </thead>
      <tbody>
        {transfers.map((t, i) => {
          const id = t.extrinsicHash ?? `${t.blockNumber}-${i}`
          const target = t.extrinsicHash
            ? `/tx/${t.blockNumber}?hash=${encodeURIComponent(t.extrinsicHash)}`
            : `/block/${t.blockNumber}`
          return (
            <tr key={`${t.blockNumber}-${id}-${i}`} className="border-b border-awz-border/60 last:border-0 hover:bg-awz-raised transition-colors">
              <td className="px-5 py-3.5">
                <span className="flex items-center gap-2">
                  <Link to={target} className="font-mono text-sm text-awz-gold hover:underline">
                    {short(id)}
                  </Link>
                  <CopyIcon value={id} />
                </span>
              </td>
              <td className="px-3 py-3.5 text-sm text-awz-text whitespace-nowrap">
                {t.timestamp != null ? timeAgo(t.timestamp) : DASH}
              </td>
              <td className="px-3 py-3.5">
                <Link to={`/block/${t.blockNumber}`} className="text-sm text-awz-gold hover:underline">
                  {t.blockNumber.toLocaleString()}
                </Link>
              </td>
              <td className="px-5 py-3.5">
                {/* The indexer's recent feed only carries RIZ transfers today. */}
                <TxTypeBadge type="Transfer" />
              </td>
            </tr>
          )
        })}
      </tbody>
    </table>
  )
}

function BlocksTable({ blocks }: { blocks: IndexerBlock[] }) {
  if (blocks.length === 0) {
    return <EmptyRow text="Loading the latest blocks…" />
  }
  return (
    <table className="w-full min-w-[520px] border-collapse">
      <thead>
        <tr className="border-b border-awz-border text-left text-sm text-awz-muted">
          <th className="px-5 py-3 font-semibold">Block</th>
          <th className="px-3 py-3 font-semibold">Time</th>
          <th className="px-3 py-3 font-semibold">Transactions</th>
          <th className="px-5 py-3 font-semibold text-right">Status</th>
        </tr>
      </thead>
      <tbody>
        {blocks.map((b) => (
          <tr key={b.blockNumber} className="border-b border-awz-border/60 last:border-0 hover:bg-awz-raised transition-colors">
            <td className="px-5 py-3.5">
              <Link to={`/block/${b.blockNumber}`} className="text-sm font-semibold text-awz-gold hover:underline">
                {b.blockNumber.toLocaleString()}
              </Link>
            </td>
            <td className="px-3 py-3.5 text-sm text-awz-text whitespace-nowrap">
              {b.timestamp != null ? timeAgo(b.timestamp) : DASH}
            </td>
            <td className="px-3 py-3.5 text-sm text-awz-text">{b.extrinsicCount}</td>
            <td className="px-5 py-3.5 text-right">
              <span className="inline-flex items-center gap-1.5 text-xs font-medium text-awz-gold">
                <span className="h-1.5 w-1.5 rounded-full bg-awz-lime" /> Confirmed
              </span>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}

function LatestActivity({ blocks, transfers }: { blocks: IndexerBlock[]; transfers: RecentTransfer[] }) {
  const [tab, setTab] = useState<'tx' | 'blocks'>('tx')
  const tabCls = (on: boolean) =>
    `pb-3 -mb-px text-base font-semibold border-b-2 transition-colors ${
      on ? 'text-awz-text border-awz-lime' : 'text-awz-muted border-transparent hover:text-awz-text'
    }`
  return (
    <Card className="overflow-hidden flex flex-col">
      <div className="flex items-end gap-6 px-5 pt-4 border-b border-awz-border">
        <button className={tabCls(tab === 'tx')} onClick={() => setTab('tx')}>Latest Transactions</button>
        <button className={tabCls(tab === 'blocks')} onClick={() => setTab('blocks')}>Latest Blocks</button>
      </div>
      <div className="overflow-x-auto flex-1">
        {tab === 'tx'
          ? <TransactionsTable transfers={transfers.slice(0, 8)} />
          : <BlocksTable blocks={blocks.slice(0, 8)} />}
      </div>
      <Link
        to="/blocks"
        className="flex items-center justify-center gap-2 py-3.5 border-t border-awz-border text-sm font-semibold text-awz-muted hover:text-awz-gold transition-colors"
      >
        {tab === 'tx' ? 'View all transactions' : 'View all blocks'} <ArrowRight size={15} />
      </Link>
    </Card>
  )
}

/* ── Activity chart ──────────────────────────────────────────────── */

function ActivityChart({ points, tps }: { points: { t: number; tps: number }[]; tps: number }) {
  const { theme } = useTheme()
  const dark = theme === 'dark'
  const bar = dark ? '#C5F82A' : '#9ACD12'
  const grid = dark ? '#26281F' : '#E2E5DA'
  const axis = dark ? '#8C9184' : '#62675C'
  const data = points.slice(-40).map((p) => ({
    time: new Date(p.t).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' }),
    tps: Number(p.tps.toFixed(3)),
  }))

  return (
    <Card className="p-5 flex flex-col">
      <div className="flex items-start justify-between gap-3 mb-4">
        <div>
          <h2 className="flex items-center gap-1.5 text-base font-semibold text-awz-text">
            Network Activity
            <Hint text="How many transactions the network is handling each second, updated live as new blocks arrive." />
          </h2>
          <p className="text-sm text-awz-muted mt-0.5">Transactions per second, live</p>
        </div>
        <span className="px-3 py-1.5 rounded-lg bg-awz-lime text-awz-ink text-sm font-semibold whitespace-nowrap">
          {tps.toFixed(2)} / sec
        </span>
      </div>
      <div className="flex-1 min-h-[260px]">
        {data.length > 1 ? (
          <ResponsiveContainer width="100%" height="100%" minHeight={260}>
            <BarChart data={data} margin={{ top: 4, right: 4, bottom: 0, left: -18 }}>
              <CartesianGrid vertical={false} stroke={grid} strokeDasharray="4 4" />
              <XAxis dataKey="time" tick={{ fill: axis, fontSize: 11 }} tickLine={false} axisLine={false} minTickGap={40} />
              <YAxis tick={{ fill: axis, fontSize: 11 }} tickLine={false} axisLine={false} />
              <Tooltip
                cursor={{ fill: dark ? 'rgba(197,248,42,0.08)' : 'rgba(86,122,0,0.08)' }}
                content={({ active, payload, label }) => {
                  if (!active || !payload?.length) return null
                  return (
                    <div className="bg-awz-surface border border-awz-border rounded-lg px-3 py-2 text-sm text-awz-text shadow-lg">
                      <div className="text-awz-muted text-xs">{label}</div>
                      <div className="font-semibold">{payload[0].value as number} per sec</div>
                    </div>
                  )
                }}
              />
              <Bar dataKey="tps" fill={bar} radius={[3, 3, 0, 0]} isAnimationActive={false} />
            </BarChart>
          </ResponsiveContainer>
        ) : (
          <div className="h-full min-h-[260px] flex items-center justify-center text-sm text-awz-muted">
            Collecting live activity…
          </div>
        )}
      </div>
    </Card>
  )
}

/* ── About the network ───────────────────────────────────────────── */

function AboutCard() {
  const points = [
    { icon: <Inbox size={18} />, title: 'Apps come to you', text: 'Developers deliver apps straight to wallet inboxes — no app store in between.' },
    { icon: <Coins size={18} />, title: 'Get rewarded', text: 'People earn RIZ for genuinely trying the apps that reach them.' },
    { icon: <ShieldCheck size={18} />, title: 'Quantum-safe accounts', text: 'Every wallet is protected by next-generation signatures built to resist future quantum computers.' },
  ]
  return (
    <Card className="p-5 sm:p-6">
      <div className="flex flex-col lg:flex-row lg:items-center gap-5 lg:gap-10">
        <div className="lg:max-w-xs">
          <h2 className="text-lg font-bold text-awz-text">What is Awarizon?</h2>
          <p className="text-sm text-awz-muted mt-1.5 leading-relaxed">
            A blockchain where your wallet is also an inbox. This explorer shows everything happening on {AWARIZON_CHAIN.chainName}, in plain language.
          </p>
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-4 flex-1">
          {points.map((p) => (
            <div key={p.title} className="bg-awz-raised border border-awz-border/70 rounded-xl p-4 flex flex-col gap-2">
              <span className="h-9 w-9 rounded-lg bg-awz-lime text-awz-ink flex items-center justify-center">{p.icon}</span>
              <span className="text-sm font-semibold text-awz-text">{p.title}</span>
              <span className="text-sm text-awz-muted leading-snug">{p.text}</span>
            </div>
          ))}
        </div>
      </div>
    </Card>
  )
}

/* ── Overview ────────────────────────────────────────────────────── */
export function Overview() {
  const { data: stats } = useNetworkStats()
  const { data: idxStats } = useIndexerStats()
  const { data: accountCount } = useAccountCount()
  const { data: validatorCount } = useValidatorCount()
  const { data: validatorStakeTotal } = useValidatorStakeTotal()
  const { tps, tpsHistory, latestBlockNumber: rpcLatestBlockNumber } = useLiveChainData()
  const { blocks: idxBlocks, latestBlockNumber: idxLatestBlockNumber } = useIndexerLiveBlocks()
  const { data: recentTransfers } = useRecentTransfers(10)

  // Indexer seeds instantly from REST; fall back to the live chain head.
  const latestBlockNumber = idxLatestBlockNumber || rpcLatestBlockNumber

  const [totalIssuance, setTotalIssuance] = useState<bigint | null>(null)
  useEffect(() => {
    let mounted = true
    getClient()
      .then(async (client) => {
        const result = await (client.getApi().query.balances as any).totalIssuance()
        if (mounted) setTotalIssuance(BigInt(result.toString()))
      })
      .catch(console.error)
    return () => { mounted = false }
  }, [])

  // Re-render every 5 s so "x seconds ago" keeps ticking.
  const [, setTick] = useState(0)
  useEffect(() => {
    const id = setInterval(() => setTick((n) => n + 1), 5000)
    return () => clearInterval(id)
  }, [])

  /* ── derived ──────────────────────────────────────────────────── */
  // Staked = developer stakes + validator self-stake + delegations.
  const developerStaked = stats?.total_staked != null ? BigInt(stats.total_staked) : null
  const totalStaked = developerStaked !== null || validatorStakeTotal !== undefined
    ? (developerStaked ?? 0n) + (validatorStakeTotal ?? 0n)
    : null
  const stakedPct = totalStaked !== null && totalIssuance && totalIssuance > 0n
    ? Number((totalStaked * 10000n) / totalIssuance) / 100
    : null

  const cycleProgress = latestBlockNumber > 0 ? ((latestBlockNumber % CYCLE_BLOCKS) / CYCLE_BLOCKS) * 100 : 0

  const supplyStr     = totalIssuance !== null ? formatRizAmount(totalIssuance) : DASH
  const stakedStr     = totalStaked !== null ? formatRizAmount(totalStaked) : DASH
  const rewardsStr    = stats?.inbox_reserve_balance != null ? formatRizAmountStr(stats.inbox_reserve_balance) : DASH
  const cycleStr      = stats?.current_epoch != null ? stats.current_epoch.toLocaleString() : DASH
  const nextCycleStr  = latestBlockNumber > 0 ? calcEpochCountdown(latestBlockNumber) : DASH
  const validatorStr  = validatorCount != null ? Number(validatorCount).toLocaleString() : DASH
  // Real transfer count from the indexer (chain totals include one
  // housekeeping entry per block and overcount activity).
  const totalTxStr    = idxStats?.totalTransfers != null ? idxStats.totalTransfers.toLocaleString() : DASH
  const blockStr      = latestBlockNumber > 0 ? latestBlockNumber.toLocaleString() : DASH
  const tpsStr        = latestBlockNumber > 0 ? tps.toFixed(2) : DASH
  const deliveriesStr = stats?.total_deliveries != null ? stats.total_deliveries.toLocaleString() : DASH
  const walletsStr    = accountCount != null ? accountCount.toLocaleString() : (stats?.total_wallets != null ? stats.total_wallets.toLocaleString() : DASH)
  const campaignsStr  = stats?.active_campaigns != null ? stats.active_campaigns.toLocaleString() : DASH

  return (
    <div className="flex flex-col gap-5">

      {/* ── Hero (always dark, like the brand) ───────────────────── */}
      <section className="relative overflow-hidden rounded-2xl border border-awz-border bg-black px-5 sm:px-8 py-8 sm:py-12">
        {/* 3D shapes artwork, hue-shifted from gold to the brand yellow-green,
            with a left-side fade so the title and search stay readable. */}
        <img
          src="/banner.jpg"
          alt=""
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 h-full w-full object-cover object-right opacity-100 [filter:hue-rotate(30deg)_saturate(1.6)_brightness(1.25)]"
        />
        <div className="pointer-events-none absolute inset-0 bg-gradient-to-r from-black via-black/80 to-transparent" />
        <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/60 via-transparent to-transparent" />
        <div className="relative max-w-3xl">
          <span className="inline-flex items-center gap-2 px-3 py-1 rounded-full border border-[#C5F82A]/30 bg-[#C5F82A]/10 text-[#C5F82A] text-xs font-semibold">
            <span className="h-1.5 w-1.5 rounded-full bg-[#C5F82A] animate-pulse" />
            {AWARIZON_CHAIN.chainName}
          </span>
          <h1 className="mt-4 text-3xl sm:text-4xl font-extrabold tracking-tight text-white">
            Awarizon <span className="text-[#C5F82A]">Explorer</span>
          </h1>
          <p className="mt-2 text-base text-white/70 max-w-xl">
            Look up any wallet, transaction or block — and watch apps reach people on the network in real time.
          </p>
          <div className="mt-6">
            <SearchField hero />
          </div>
        </div>
      </section>

      {/* ── Headline stats ───────────────────────────────────────── */}
      <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-4">
        <StatCard
          title="RIZ Supply"
          hint="RIZ is the Awarizon network's own currency. This is every RIZ that exists right now."
          value={supplyStr}
          unit="RIZ"
        >
          <SubStat label="Staked" hint="RIZ locked up by developers and validators to take part in the network.">
            {stakedStr} RIZ{stakedPct !== null && <span className="text-awz-muted font-normal"> ({stakedPct.toFixed(2)}%)</span>}
          </SubStat>
          <SubStat label="Rewards pool" hint="RIZ set aside to reward people for engaging with apps delivered to their wallet.">
            {rewardsStr} RIZ
          </SubStat>
        </StatCard>

        <StatCard
          title="Network Cycle"
          hint="The network runs in cycles of about a day. Validator rewards and changes happen at the end of each one."
          value={<span className="text-awz-gold">{cycleStr}</span>}
          extra={
            <span className="flex items-center gap-2 text-sm text-awz-muted">
              <span className="h-1.5 w-20 rounded-full bg-awz-border overflow-hidden">
                <span className="block h-full bg-awz-lime" style={{ width: `${cycleProgress}%` }} />
              </span>
              {cycleProgress.toFixed(0)}%
            </span>
          }
        >
          <SubStat label="Next cycle in">
            <span className="flex items-center gap-1.5"><RefreshCw size={14} className="text-awz-muted" />{nextCycleStr}</span>
          </SubStat>
          <SubStat label="Validators" hint="Independent computers that confirm transactions and keep the network secure.">
            {validatorStr}
          </SubStat>
        </StatCard>

        <StatCard
          title="Transactions"
          hint="Total RIZ transfers recorded on the network so far."
          value={totalTxStr}
        >
          <SubStatPair>
            <SubStat label="Latest block" hint="Transactions are grouped into blocks. A new block is added every few seconds.">
              {blockStr}
            </SubStat>
            <SubStat label="Wallets">{walletsStr}</SubStat>
          </SubStatPair>
          <SubStatPair>
            <SubStat label="Speed" hint="Transactions handled per second, measured live.">
              <span className="text-awz-gold">{tpsStr}</span> <span className="text-sm font-normal text-awz-muted">/ sec</span>
            </SubStat>
            <SubStat label="New block every">~3 sec</SubStat>
          </SubStatPair>
        </StatCard>

        <StatCard
          title="Apps Delivered"
          hint="How many times developers have delivered an app straight into someone's wallet inbox."
          value={deliveriesStr}
        >
          <SubStat label="Active app campaigns" hint="Developers currently sending their app to wallets.">
            <span className="flex items-center gap-1.5"><Megaphone size={14} className="text-awz-muted" />{campaignsStr}</span>
          </SubStat>
          <SubStat label="Wallets on the network">
            <span className="flex items-center gap-1.5"><Wallet size={14} className="text-awz-muted" />{walletsStr}</span>
          </SubStat>
        </StatCard>
      </div>

      {/* ── Activity ─────────────────────────────────────────────── */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <LatestActivity blocks={idxBlocks} transfers={recentTransfers ?? []} />
        <ActivityChart points={tpsHistory} tps={tps} />
      </div>

      {/* ── Quick links ──────────────────────────────────────────── */}
      <div className="grid grid-cols-2 lg:grid-cols-4 gap-4">
        {[
          { to: '/tokens', icon: <Coins size={18} />, label: 'Tokens', text: 'Coins created on Awarizon' },
          { to: '/nfts', icon: <Activity size={18} />, label: 'NFTs', text: 'Digital collectibles' },
          { to: '/campaigns', icon: <Send size={18} />, label: 'App Campaigns', text: 'Apps being delivered' },
          { to: '/validators', icon: <ShieldCheck size={18} />, label: 'Validators', text: 'Who secures the network' },
        ].map((q) => (
          <Link
            key={q.to}
            to={q.to}
            className="group bg-awz-surface border border-awz-border rounded-2xl p-4 flex items-center gap-3 hover:border-awz-gold/50 transition-colors"
          >
            <span className="h-10 w-10 rounded-xl bg-awz-raised border border-awz-border text-awz-gold flex items-center justify-center group-hover:bg-awz-lime group-hover:text-awz-ink group-hover:border-awz-lime transition-colors">
              {q.icon}
            </span>
            <span className="flex flex-col min-w-0">
              <span className="text-sm font-semibold text-awz-text">{q.label}</span>
              <span className="text-xs text-awz-muted truncate">{q.text}</span>
            </span>
          </Link>
        ))}
      </div>

      <AboutCard />
    </div>
  )
}
