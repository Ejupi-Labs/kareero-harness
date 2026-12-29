/** Opens the question about typed text by naming where the chosen exit goes. */
export function departureWording(opener: HTMLElement | null, leavesGoal: boolean) {
  if (leavesGoal) return 'Leaving this goal';
  if (opener?.dataset.returnsTo === 'agent-session') return 'Going back to the agent session';
  // Every other exit stays in the goal, and its own label says where it goes.
  return opener?.tagName === 'BUTTON' ? 'Continuing with “' + opener.textContent!.trim() + '”' : 'Moving elsewhere in this goal';
}
