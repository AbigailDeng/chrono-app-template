export type Poster = {
  title: string
  subject?: { zh?: string; en?: string }
  artwork?: 'lake' | 'dunes' | 'forest'
}

// Replace this list to customize the queue. Only the editable title is required.
export const posters: Poster[] = [
  { title: '去湖边，等一场日出', subject: { zh: '湖畔清晨', en: 'Morning lake' }, artwork: 'lake' },
  { title: '穿过风吹过的沙丘', subject: { zh: '沙丘漫游', en: 'Dune walks' }, artwork: 'dunes' },
  { title: '在林间，放慢脚步', subject: { zh: '森林小径', en: 'Forest trail' }, artwork: 'forest' },
]
