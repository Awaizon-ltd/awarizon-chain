'use client'

import Link from 'next/link'
import { useRouter, useSearchParams } from 'next/navigation'
import { ArrowLeft } from 'lucide-react'
import PageHeader from '../components/ui/PageHeader'
import RegisterAppForm from '../components/apps/RegisterAppForm'
import VerifiedNotice from '../components/VerifiedNotice'

export default function CreateApp() {
  const router = useRouter()
  const params = useSearchParams()
  // ?next=/campaigns/create returns there with the new app selected.
  const next = params.get('next')

  return (
    <div className="space-y-6">
      <PageHeader
        back={
          <Link href="/apps" className="inline-flex items-center gap-1.5 text-sm text-dev-muted hover:text-dev-text w-fit">
            <ArrowLeft className="w-4 h-4" /> All apps
          </Link>
        }
        title="Create app"
        subtitle="Fill in your store listing. You'll see a live preview of how it looks in people's inboxes."
      />
      <VerifiedNotice />
      <RegisterAppForm
        onCancel={() => router.back()}
        onRegistered={hash => {
          router.push(next
            ? `${next}?manifestHash=${encodeURIComponent(hash)}`
            : `/apps/${encodeURIComponent(hash)}?published=1`)
        }}
      />
    </div>
  )
}
