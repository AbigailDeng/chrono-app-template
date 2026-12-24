import { validAppearance, validService, restoreAppearance } from './browserPolicy.ts'

export const layouts = ['workspace', 'gallery', 'focus', 'corporate', 'observatory'] as const
export const themes = ['nyx', 'cma', 'chronoai', 'holo', 'matrix', 'light'] as const

export type Layout = typeof layouts[number]
export type Theme = typeof themes[number]
export type AgentService = { id: string; catalogSlug?: string }
export const moduleKeys = ['notifications', 'activity', 'connections', 'analytics'] as const
export type ModuleKey = typeof moduleKeys[number]
export type Modules = Partial<Record<ModuleKey, boolean>>

export function isModules(value: unknown): value is Modules {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false
  return Object.entries(value).every(([key, flag]) => moduleKeys.some(name => name === key) && typeof flag === 'boolean')
}

export type AppConfig = { modules?: Modules; name: string; permissionNamespace: string; layout: Layout; theme: Theme; assistant?: boolean; agentService?: AgentService }

export function isAppConfig(value: unknown): value is AppConfig {
  if (!value || typeof value !== 'object') return false
  const record = value as Record<string, unknown>
  if (record.modules !== undefined && !isModules(record.modules)) return false
  const service = record.agentService as Partial<AgentService> | null | undefined
  const validId = typeof service?.id === 'string' && service.id.length > 0
  const slug = service?.catalogSlug
  const validSlug = slug === undefined || (typeof slug === 'string' && /^[a-z0-9][a-z0-9-]{0,127}$/.test(slug))
  const name = record.name
  const validName = typeof name === 'string' && name.length > 0 && name === name.trim() &&
    [...name].length <= 80 && !/\p{Cc}/u.test(name)
  return typeof record.permissionNamespace === 'string' && /^[a-z][a-z0-9-]{0,63}$/.test(record.permissionNamespace) &&
    validAppearance(validName, layouts.some(id => id === record.layout), themes.some(id => id === record.theme),
    record.assistant === undefined || typeof record.assistant === 'boolean', validService(service !== undefined, validId, validSlug))
}

export function storedDraft(raw: string | null, base: AppConfig): AppConfig {
  if (!raw) return base
  try {
    const saved = JSON.parse(raw)
    if (restoreAppearance(isAppConfig(saved?.base) && isAppConfig(saved?.draft),
        saved?.base?.name === base.name, saved?.base?.layout === base.layout, saved?.base?.theme === base.theme)) {
      return { ...base, layout: saved.draft.layout, theme: saved.draft.theme, name: saved.draft.name }
    }
  } catch { /* Older or incomplete browser data can be discarded. */ }
  return base
}

export function configFile({ name, permissionNamespace, layout, theme, modules }: AppConfig): string {
  return JSON.stringify({ name, permissionNamespace, layout, theme, modules: isModules(modules) ? modules : undefined }, null, 2) + '\n'
}
