import { useEffect, useState } from 'react'
import { ArrowRight, Check, Languages, LockKeyhole, RotateCcw, Undo2 } from 'lucide-react'
import { messages } from '../messages'
import { useMonitor } from './Monitor'
import { Badge, Button, Feedback, Input } from '../ui/Controls'
import './review.css'

const designs = ['lake', 'dune', 'pine'] as const
type Design = typeof designs[number]
type Draft = { headline?: string; status: 'waiting' | 'approved' | 'returned' }

export function Review({ initialLocale }: { initialLocale: 'en' | 'zh' }) {
  const [locale, setLocale] = useState(initialLocale)
  const [active, setActive] = useState<Design>('lake')
  const [drafts, setDrafts] = useState<Record<Design, Draft>>({
    lake: { status: 'waiting' }, dune: { status: 'waiting' }, pine: { status: 'waiting' },
  })
  const [invalid, setInvalid] = useState(false)
  const t = messages(locale, 'review')
  const { record, panel } = useMonitor(locale)
  const { status, headline = t[active + 'Headline'] } = drafts[active]
  const next = designs.find(id => drafts[id].status === 'waiting')
  const reviewed = designs.filter(id => drafts[id].status !== 'waiting').length
  const alternate = locale === 'zh' ? 'en' : 'zh'

  useEffect(() => {
    document.documentElement.lang = locale
    document.title = t.title + ' · Waypoint'
  }, [locale, t.title])

  function select(id: Design) {
    setActive(id)
    setInvalid(false)
  }

  function update(change: Partial<Draft>) {
    setDrafts(current => ({ ...current, [active]: { ...current[active], ...change } }))
    setInvalid(false)
  }

  function decide(result: 'approved' | 'returned') {
    if (!headline.trim()) { setInvalid(true); return }
    update({ status: result })
    record(result === 'approved' ? 'demo_review_approved' : 'demo_review_returned')
  }

  return <div className="review ui-sample" data-theme="light">
    <header><div className="review-bar">
      <strong><span aria-hidden="true">W</span> Waypoint</strong>
      <Badge>{t.sample}</Badge>
      <button lang={alternate} onClick={() => {
        history.replaceState(history.state, '', '/' + alternate + '/demo')
        setLocale(alternate)
      }}><Languages size={16} />{t.language}</button>
    </div></header>
    <main>
      <div className="review-top">
        <div><p>{t.project}</p><h1>{t.title}</h1><p>{t.subtitle}</p></div>
        <div className="review-meter" role="status">
          <span>{next ? t.progress : t.complete}</span><b>{reviewed} / {designs.length}</b>
          <progress aria-label={t.progress} max={designs.length} value={reviewed} />
        </div>
      </div>
      <div className="review-grid">
        <section className="review-queue" aria-labelledby="queue">
          <h2 id="queue">{t.queue}</h2>
          {designs.map(id => {
            const state = drafts[id].status
            return <button key={id} aria-pressed={active === id} onClick={() => select(id)}>
              <span className={'review-art ' + id} aria-hidden="true"><Scenery id={id} /></span>
              <span><b>{t[id]}</b><small>{t[id + 'Channel']}</small></span>
              <Badge tone={state === 'approved' ? 'success' : state === 'returned' ? 'error' : 'neutral'}>{t[state]}</Badge>
            </button>
          })}
        </section>
        <section className="review-detail" aria-label={t.edit}>
          <div className="review-caption"><h2>{t[active]}</h2><span>{t.preview}</span></div>
          <div className={'review-poster review-art ' + active}>
            <Scenery id={active} />
            <span>WAYPOINT &nbsp; / &nbsp; 0{designs.indexOf(active) + 1}</span>
            <strong>{headline.trim() || '…'}</strong>
          </div>
          {status === 'waiting' ? <form noValidate onSubmit={event => { event.preventDefault(); decide('approved') }}>
            <Input label={t.headline} value={headline} isRequired maxLength={60}
              error={invalid ? t.empty : undefined} onChange={value => update({ headline: value })} />
            <div className="review-actions">
              <Button color="secondary" iconLeading={<Undo2 size={16} />} onPress={() => decide('returned')}>{t.return}</Button>
              <Button iconLeading={<Check size={17} />} type="submit">{t.approve}</Button>
            </div>
          </form> : <>
            <Feedback kind={status === 'approved' ? 'success' : 'info'}>{t[status + 'Note']}</Feedback>
            <div className="review-actions">
              <Button color="secondary" iconLeading={<RotateCcw size={16} />} onPress={() => update({ status: 'waiting' })}>{t.undo}</Button>
              {next && <Button iconLeading={<ArrowRight size={16} />} onPress={() => select(next)}>{t.next}</Button>}
            </div>
          </>}
        </section>
        {panel}
      </div>
      <footer><LockKeyhole size={14} />{t.privacy}</footer>
    </main>
  </div>
}

function Scenery({ id }: { id: Design }) {
  return <svg viewBox="0 0 800 320" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
    <rect width="800" height="320" fill="var(--sky)" />
    <circle cx="554" cy="109" r="77" fill="#fff0b8" />
    <path fill="var(--far)" d="M0 129 104 73 147 100 210 89 290 145 347 128 411 159 528 123 591 145 680 83 752 120 800 110V320H0Z" />
    {id === 'dune' ? <>
      <path fill="#d7763c" d="M0 260Q170 214 317 155T652 168L800 123V320H0Z" />
      <path fill="#f9b951" d="M317 155Q471 91 652 168Q455 154 390 207Q431 158 317 155Z" />
      <path fill="#a2402f" d="M0 121Q224 106 452 218Q603 244 800 116V320H0Z" />
    </> : <>
      <path fill="var(--middle)" d="M0 90 123 142 217 120 372 186 486 149 582 172 705 129 800 142V320H0Z" />
      <path fill="var(--water)" d="M0 183H800V320H0Z" />
      <path stroke="#fff4c2" strokeWidth="3" opacity=".65" d="M514 189h85m-65 8h46m-70 11h100m-57 14h38m-72 6h56m-22 16h34" />
      <path fill="var(--near)" d="M0 102 129 137 200 170 442 215 296 225 438 241 315 263 0 285ZM800 92 727 146 660 168 607 189 800 198Z" />
    </>}
    <path fill="var(--near)" d="M0 213Q175 187 389 260Q591 300 800 203V320H0Z" />
    {id !== 'dune' && [18, 55, 85, 121, 182, 216, 648, 680, 734, 772, 798].map((x, i) =>
      <path key={x} transform={'translate(' + x + ' ' + (x < 400 ? 237 : 258) + ') scale(' + ((i % 3 + 2) * (id === 'pine' ? .56 : .36)) + ')'}
        fill="var(--near)" d="M0 -95 -11 -59 -5 -63 -17 -36 -9 -42 -23 -11 -3 -15 -3 8 3 8 3 -15 23 -11 9 -42 17 -36 5 -63 11 -59Z" />)}
    <path stroke="var(--near)" fill="none" strokeWidth="2.5" d="M367 65q9 -1 15 7q2 -8 12 -12m10 -14q7 0 12 6q3 -6 10 -8m-7 31q7 0 12 5q4 -6 10 -7" />
  </svg>
}
