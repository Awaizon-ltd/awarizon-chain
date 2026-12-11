'use client'

import { useEffect, useMemo, useState } from 'react'
import {
  CheckCircle2, ShieldCheck, UserPlus, Wallet, Lock, Archive, Copy, Check,
} from 'lucide-react'
import { useWalletStore } from '../store/walletStore'
import Button from '../components/ui/Button'
import Badge from '../components/ui/Badge'
import StatCard from '../components/ui/StatCard'
import PageHeader from '../components/ui/PageHeader'
import SignInPrompt from '../components/SignInPrompt'
import { MIN_DEVELOPER_STAKE_RIZ } from '../constants'

// devStatus.stake is a formatted string ("5,000.0000 RIZ") from the SDK.
function parseRiz(s: string | undefined): number {
  return s ? parseFloat(s.replace(/[^0-9.]/g, '')) || 0 : 0
}

function fmt(n: number): string {
  return n.toLocaleString(undefined, { maximumFractionDigits: 2 })
}

function StepRow({ n, title, done, children }: {
  n: number; title: string; done: boolean; children: React.ReactNode
}) {
  return (
    <div className="flex gap-4 p-5 sm:p-6">
      <div className={`w-8 h-8 rounded-full flex items-center justify-center flex-shrink-0 text-sm font-semibold ${
        done ? 'bg-dev-lime text-dev-ink' : 'bg-dev-surface2 text-dev-muted border border-dev-border'
      }`}>
        {done ? <Check className="w-4 h-4" /> : n}
      </div>
      <div className="flex-1 min-w-0">
        <div className="flex items-center gap-2 flex-wrap">
          <h3 className="font-semibold text-dev-text">{title}</h3>
          {done && <Badge label="Done" variant="success" />}
        </div>
        <div className="mt-1.5">{children}</div>
      </div>
    </div>
  )
}

export default function Account() {
  const { signer, provider, connected, address } = useWalletStore()

  const [devStatus, setDevStatus] = useState<any>(null)
  const [balance, setBalance] = useState<{ free: string; reserved: string } | null>(null)
  const [loading, setLoading] = useState(true)
  const [busy, setBusy] = useState<'register' | 'verify' | null>(null)
  const [amount, setAmount] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [copied, setCopied] = useState(false)

  const load = async () => {
    if (!provider || !address) return
    try {
      const [status, bal] = await Promise.all([
        provider.developer.status(address),
        provider.wallet.balance(address),
      ])
      setDevStatus(status)
      setBalance({ free: bal.free, reserved: bal.reserved })
    } catch {}
  }

  useEffect(() => {
    // Reset first so a previous account's state never shows for a new one.
    setDevStatus(null)
    setBalance(null)
    setLoading(true)
    load().finally(() => setLoading(false))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [provider, address])

  const deposit = parseRiz(devStatus?.stake)
  const remaining = Math.max(0, MIN_DEVELOPER_STAKE_RIZ - deposit)
  const pct = Math.min(100, (deposit / MIN_DEVELOPER_STAKE_RIZ) * 100)

  // Reserved = deposit + amounts held while your listings/campaigns exist.
  const heldForListings = useMemo(() => {
    if (!balance || !devStatus) return null
    return Math.max(0, parseRiz(balance.reserved) - deposit)
  }, [balance, devStatus, deposit])

  const register = async () => {
    if (!signer) return
    setBusy('register')
    setError(null)
    try {
      await signer.developer.register()
      await load()
    } catch (err: any) {
      setError(err.message ?? 'Something went wrong. Please try again.')
    } finally {
      setBusy(null)
    }
  }

  const verify = async () => {
    if (!signer || !amount) return
    setBusy('verify')
    setError(null)
    try {
      await signer.developer.stake(amount)
      setAmount('')
      await load()
    } catch (err: any) {
      setError(err.message ?? 'Something went wrong. Please try again.')
    } finally {
      setBusy(null)
    }
  }

  if (!connected) return <SignInPrompt />

  const registered = !!devStatus
  const verified = !!devStatus?.verified

  return (
    <div className="space-y-6">
      <PageHeader
        title="Developer account"
        subtitle="Set up your account once, then publish as many apps as you like."
        action={
          verified
            ? <span className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-yellow-400/10 text-yellow-400 text-sm font-semibold"><ShieldCheck className="w-4 h-4" /> Verified developer</span>
            : null
        }
      />

      {loading ? (
        <div className="glass p-10 text-center text-dev-muted text-sm">Loading your account…</div>
      ) : (
        <div className="glass divide-y divide-dev-border overflow-hidden">
          <StepRow n={1} title="Create your developer account" done={registered}>
            {registered ? (
              <p className="text-sm text-dev-muted">Your account is ready.</p>
            ) : (
              <div className="space-y-3">
                <p className="text-sm text-dev-muted">Free, and takes a single click.</p>
                <Button loading={busy === 'register'} onClick={register}>
                  <UserPlus className="w-4 h-4" /> Create account
                </Button>
              </div>
            )}
          </StepRow>

          <StepRow n={2} title="Get verified" done={verified}>
            {verified ? (
              <p className="text-sm text-dev-muted">
                You can publish apps and launch campaigns. Your apps go straight to people's
                main inbox and show a verified badge.
              </p>
            ) : (
              <div className={`space-y-4 ${registered ? '' : 'opacity-50 pointer-events-none'}`}>
                <p className="text-sm text-dev-muted max-w-xl">
                  Add a security deposit of {MIN_DEVELOPER_STAKE_RIZ.toLocaleString()} RIZ. It stays
                  in your account and shows people you're a real developer — it's what keeps spam
                  out of their inboxes.
                </p>
                <div className="max-w-md">
                  <div className="flex justify-between text-xs text-dev-muted mb-1.5">
                    <span>{fmt(deposit)} RIZ added</span>
                    <span>{MIN_DEVELOPER_STAKE_RIZ.toLocaleString()} RIZ needed</span>
                  </div>
                  <div className="bg-dev-surface2 rounded-full h-2 overflow-hidden">
                    <div className="bg-dev-lime h-full rounded-full transition-all" style={{ width: `${pct}%` }} />
                  </div>
                </div>
                <div className="flex flex-col sm:flex-row gap-3 max-w-md">
                  <div className="relative flex-1">
                    <input
                      type="number"
                      value={amount}
                      onChange={e => setAmount(e.target.value)}
                      placeholder={String(remaining)}
                      className="field pr-14"
                    />
                    <span className="absolute right-4 top-1/2 -translate-y-1/2 text-sm text-dev-faint">RIZ</span>
                  </div>
                  <Button loading={busy === 'verify'} disabled={!amount || busy !== null} onClick={verify}>
                    Add deposit
                  </Button>
                </div>
                {remaining > 0 && (
                  <button
                    onClick={() => setAmount(String(remaining))}
                    className="text-sm text-yellow-400 font-medium hover:underline"
                  >
                    Add the remaining {fmt(remaining)} RIZ
                  </button>
                )}
              </div>
            )}
          </StepRow>
        </div>
      )}

      {error && (
        <div className="rounded-2xl p-4 bg-red-500/10 border border-red-500/30 text-red-700 dark:text-red-400 text-sm">
          {error}
        </div>
      )}

      {registered && (
        <>
          <h2 className="text-lg font-semibold pt-2">Balance</h2>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
            <StatCard label="Available" value={balance?.free ?? '—'} icon={Wallet}
              tooltip="RIZ you can spend right now." />
            <StatCard label="Security deposit" value={devStatus?.stake ?? '—'} icon={Lock} accent={verified}
              tooltip="The deposit that keeps your account verified." />
            <StatCard label="Held for your listings" value={heldForListings !== null ? `${fmt(heldForListings)} RIZ` : '—'} icon={Archive}
              tooltip="A small amount is held while your apps and campaigns are listed. You get it back when you remove them." />
          </div>
        </>
      )}

      {address && (
        <div className="glass p-5 flex flex-col sm:flex-row sm:items-center gap-3 justify-between">
          <div className="min-w-0">
            <p className="text-sm font-semibold text-dev-text">Account address</p>
            <p className="text-xs text-dev-muted mt-0.5">Share this to receive RIZ into your account.</p>
            <p className="font-mono text-xs text-dev-faint mt-2 break-all">{address}</p>
          </div>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => {
              navigator.clipboard.writeText(address)
              setCopied(true)
              setTimeout(() => setCopied(false), 1500)
            }}
          >
            {copied ? <CheckCircle2 className="w-4 h-4" /> : <Copy className="w-4 h-4" />}
            {copied ? 'Copied' : 'Copy'}
          </Button>
        </div>
      )}
    </div>
  )
}
