'use client'

import Link from 'next/link'
import { ShieldAlert } from 'lucide-react'
import { useDeveloperStatus } from '../hooks/useDeveloperStatus'

// Publishing an app and launching a campaign are the only two actions
// that need a verified account — show this just around those forms.
export default function VerifiedNotice() {
  const { status, loading } = useDeveloperStatus()

  if (loading || !status || status.verified) return null

  return (
    <div className="rounded-2xl p-4 border border-amber-500/30 bg-amber-500/10 flex items-start gap-3">
      <ShieldAlert className="w-5 h-5 text-amber-600 dark:text-amber-400 flex-shrink-0 mt-0.5" />
      <p className="text-sm text-dev-text">
        <span className="font-semibold">Verify your account to publish.</span>{' '}
        <span className="text-dev-muted">
          It's a one-time step that keeps spam out of people's inboxes.
        </span>{' '}
        <Link href="/account" className="text-yellow-400 font-semibold hover:underline">
          Verify now
        </Link>
      </p>
    </div>
  )
}
