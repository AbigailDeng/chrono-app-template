import { ApiFailure } from './api.ts'

export class UnconfirmedWrite extends Error {
  readonly requestId: string
  constructor(requestId: string) {
    super('The server did not confirm the change.')
    this.requestId = requestId
  }
}

// Only an explicit rejection or the operation's expected receipt settles a write.
export async function confirmWrite<T, R extends { status: number; ok: boolean; requestId: string }>(
  send: () => Promise<R>,
  rejection: (response: R) => Error,
  receipt: (response: R) => T,
  signal?: AbortSignal,
): Promise<T> {
  signal?.throwIfAborted()
  const response = await send().catch(error => {
    // After dispatch, browser cancellation cannot establish what the server saved.
    if (signal?.aborted) throw new UnconfirmedWrite('')
    if (error instanceof ApiFailure) throw new UnconfirmedWrite(error.requestId)
    throw error
  })
  if (response.status >= 400 && response.status < 500 && response.status !== 408) throw rejection(response)
  if (!response.ok) throw new UnconfirmedWrite(response.requestId)
  return receipt(response)
}
