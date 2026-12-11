import { Megaphone, Search } from 'lucide-react'
import { useActiveCampaignCount } from '../api/queries'
import { StatCard } from '../components/ui/StatCard'
import { Panel, SectionLabel } from '../components/ui/Panel'

export function Campaigns() {
  const { data: count } = useActiveCampaignCount()

  return (
    <div className="flex flex-col gap-5">
      <SectionLabel>App Campaigns</SectionLabel>

      <div className="grid grid-cols-2 md:grid-cols-3 gap-4">
        <StatCard
          label="Active App Campaigns"
          value={count !== undefined ? count.toLocaleString() : '—'}
        />
      </div>

      <Panel className="px-6 py-10 flex flex-col items-center text-center gap-3">
        <div className="w-11 h-11 rounded-xl bg-awz-gold/10 border border-awz-gold/20 flex items-center justify-center">
          <Megaphone size={20} className="text-awz-gold" />
        </div>
        <p className="text-awz-text text-sm font-sans">
          An app campaign is a developer sending their app straight to wallets. A full list is coming soon.
        </p>
        <p className="text-awz-muted text-xs font-sans max-w-sm flex items-center justify-center gap-1.5">
          <Search size={12} className="flex-shrink-0" /> Have a campaign ID? Paste it into the search bar to look it up.
        </p>
      </Panel>
    </div>
  )
}
