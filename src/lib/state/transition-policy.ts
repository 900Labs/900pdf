export interface InvalidTransitionEvent<StateName extends string> {
  readonly machine: string
  readonly from: StateName
  readonly to: StateName
}

export interface TransitionRejection<StateName extends string> {
  readonly ok: false
  readonly message: string
  readonly event: InvalidTransitionEvent<StateName>
}

export function rejectInvalidTransition<StateName extends string>(
  event: InvalidTransitionEvent<StateName>,
  notify: (message: string) => void
): TransitionRejection<StateName> {
  const message = `[${event.machine}] Invalid state transition "${event.from}" -> "${event.to}" ignored`
  notify(message)
  return {
    ok: false,
    message,
    event,
  }
}
