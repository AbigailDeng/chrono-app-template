export type Destination = { screen: 'history' } | { screen: 'review'; index?: number }

// Only navigate. A link must never submit a decision, change consent or invoke another URL.
export function destination(url: string, scheme: string, count: number, expoGo = false): Destination | null {
  const prefix = scheme + '://'
  let route: string
  if (scheme && url.startsWith(prefix)) route = url.slice(prefix.length)
  else if (expoGo && /^exps?:\/\/[a-z0-9.-]+(:\d+)?\/--\//i.test(url)) route = url.split('/--/').slice(1).join('/--/')
  else return null

  if (route === 'history') return { screen: 'history' }
  if (route === 'review') return { screen: 'review' }
  const match = /^review\/([1-9]\d*)$/.exec(route)
  const number = match && Number(match[1])
  return number && number <= count ? { screen: 'review', index: number - 1 } : null
}
