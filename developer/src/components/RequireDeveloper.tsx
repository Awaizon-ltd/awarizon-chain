'use client'

import Link from 'next/link'
import { UserCircle2 } from 'lucide-react'
import { useWalletStore } from '../store/walletStore'
import { useDeveloperStatus } from '../hooks/useDeveloperStatus'
import Button from './ui/Button'
import SignInPrompt from './SignInPrompt'

// Every feature route (apps, campaigns, statistics, tokens) needs a
// developer account. Creating one is free; the extra "verified" step
// (a security deposit) is only needed to publish apps and launch
// campaigns, so that notice lives on just those forms (VerifiedNotice).
export default function RequireDeveloper({
  children,
}: {
  children: React.ReactNode
}) {
  const connected = useWalletStore(s => s.connected)
  const { status, loading } = useDeveloperStatus()

  if (!connected) return <SignInPrompt />

  if (loading) {
    return <div className="text-center py-20 text-dev-muted text-sm">Loading…</div>
  }

  if (!status) {
    return (
      <div className="glass max-w-xl mx-auto mt-6 p-8 text-center">
        <UserCircle2 className="w-12 h-12 mx-auto mb-4 text-yellow-400" />
        <h2 className="text-xl font-semibold mb-2">Set up your developer account</h2>
        <p className="text-dev-muted text-sm mb-6">
          It's free and takes one click. Once it's set up you can publish apps and
          run campaigns.
        </p>
        <Link href="/account">
          <Button>Set up account</Button>
        </Link>
      </div>
    )
  }

  return <div className="space-y-6">{children}</div>
}
