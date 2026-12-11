'use client'

import { useConsoleTheme, chartColors } from '../hooks/useConsoleTheme'
import { useEffect, useState } from 'react'
import { useWalletStore } from '../store/walletStore'
import {
  BarChart, Bar, XAxis, YAxis,
  CartesianGrid, Tooltip, ResponsiveContainer,
} from 'recharts'
import {
  Megaphone, Inbox, CheckCircle2, TrendingUp, BarChart3,
} from 'lucide-react'
import StatCard from '../components/ui/StatCard'
import { INDEXER_ENDPOINT } from '../constants'

export default function Analytics() {
  const { theme } = useConsoleTheme()
  const cc = chartColors(theme)
  const { address } = useWalletStore()
  const [stats, setStats] = useState<any>(null)
  const [chartData, setChartData] =
    useState<any[]>([])
  const [loading, setLoading] = useState(true)

  useEffect(() => {
    async function load() {
      if (!address) return
      try {
        const res = await fetch(
          `${INDEXER_ENDPOINT}` +
          `/campaign-events?developer=${address}` +
          `&limit=100`
        ).then(r => r.json()).catch(() => null)

        if (res?.events) {
          const events = res.events
          const deliveries = events.filter(
            (e: any) => e.event_type === 'delivered'
          )
          const engaged = events.filter(
            (e: any) => e.event_type === 'engaged'
          )

          setStats({
            totalCampaigns: events.filter(
              (e: any) => e.event_type === 'created'
            ).length,
            totalDeliveries: deliveries.length,
            totalEngagements: engaged.length,
            engagementRate: deliveries.length > 0
              ? ((engaged.length / deliveries.length)
                * 100).toFixed(1)
              : '0',
          })

          const byDay = new Map<string, {
            deliveries: number
            engagements: number
          }>()

          for (const e of events) {
            if (!e.timestamp_ms) continue
            const day = new Date(e.timestamp_ms)
              .toLocaleDateString('en-US', {
                month: 'short', day: 'numeric'
              })
            if (!byDay.has(day)) {
              byDay.set(day, {
                deliveries: 0, engagements: 0
              })
            }
            const entry = byDay.get(day)!
            if (e.event_type === 'delivered') {
              entry.deliveries++
            }
            if (e.event_type === 'engaged') {
              entry.engagements++
            }
          }

          setChartData(
            Array.from(byDay.entries())
              .slice(-14)
              .map(([day, data]) => ({
                day, ...data
              }))
          )
        }
      } catch {}
      setLoading(false)
    }
    load()
  }, [address])

  if (loading) {
    return (
      <div className="text-center py-20 text-dev-muted">
        Loading analytics...
      </div>
    )
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-[28px] leading-tight font-semibold">Statistics</h1>
        <p className="text-dev-muted text-sm mt-1.5">How your campaigns are performing.</p>
      </div>

      <div className="grid grid-cols-2
        lg:grid-cols-4 gap-4">
        <StatCard
          label="Campaigns"
          value={stats?.totalCampaigns ?? 0}
          icon={Megaphone}
        />
        <StatCard
          label="People reached"
          value={(stats?.totalDeliveries ?? 0)
            .toLocaleString()}
          icon={Inbox}
        />
        <StatCard
          label="Opened your app"
          value={(stats?.totalEngagements ?? 0)
            .toLocaleString()}
          icon={CheckCircle2}
        />
        <StatCard
          label="Open rate"
          value={`${stats?.engagementRate ?? 0}%`}
          icon={TrendingUp}
          accent
        />
      </div>

      {chartData.length > 0 && (
        <div className="glass rounded-xl p-5">
          <h2 className="font-bold mb-5">
            Delivered vs opened, last 14 days
          </h2>
          <ResponsiveContainer width="100%" height={240}>
            <BarChart data={chartData}>
              <CartesianGrid
                strokeDasharray="3 3"
                stroke={cc.grid} vertical={false}
              />
              <XAxis
                dataKey="day"
                stroke={cc.axis}
                tick={{ fontSize: 11 }}
              />
              <YAxis
                stroke={cc.axis}
                tick={{ fontSize: 11 }}
              />
              <Tooltip
                contentStyle={{
                  background: cc.tooltipBg,
                  border: `1px solid ${cc.tooltipBorder}`,
                  color: cc.text,
                  borderRadius: 8,
                }}
              />
              <Bar
                dataKey="deliveries"
                name="Delivered"
                fill={cc.bar}
                radius={[4, 4, 0, 0]}
              />
              <Bar
                dataKey="engagements"
                name="Opened"
                fill={cc.bar2}
                radius={[4, 4, 0, 0]}
              />
            </BarChart>
          </ResponsiveContainer>
        </div>
      )}

      {chartData.length === 0 && (
        <div className="glass rounded-xl p-12
          text-center">
          <BarChart3 className="w-12 h-12 mx-auto mb-4 text-dev-faint" />
          <h2 className="font-bold text-lg mb-2">
            No data yet
          </h2>
          <p className="text-dev-muted text-sm">
            Create campaigns to see analytics here
          </p>
        </div>
      )}
    </div>
  )
}
