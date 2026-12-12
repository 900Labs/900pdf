import { rejectInvalidTransition, type InvalidTransitionEvent } from './transition-policy.js'

export type TransitionMap<StateName extends string> = Readonly<
  Record<StateName, readonly StateName[]>
>

export interface TransitionMachine<StateName extends string> {
  canTransition(from: StateName, to: StateName): boolean
  transition(from: StateName, to: StateName, notify: (message: string) => void): boolean
}

export function createTransitionMachine<StateName extends string>(
  machine: string,
  transitions: TransitionMap<StateName>
): TransitionMachine<StateName> {
  return {
    canTransition(from: StateName, to: StateName): boolean {
      return transitions[from].includes(to)
    },
    transition(from: StateName, to: StateName, notify: (message: string) => void): boolean {
      if (transitions[from].includes(to)) {
        return true
      }

      const event: InvalidTransitionEvent<StateName> = {
        machine,
        from,
        to,
      }
      rejectInvalidTransition(event, notify)
      return false
    },
  }
}
