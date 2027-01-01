// Whether the browser may delete the matches by itself. It may unless it has
// promised not to: when it runs short of space, and Safari also after seven days
// of use without a visit here. The person can always delete them, and a promise
// helps against nothing else either. So a file with a copy is still worth it.

/// `true`: promised. `false`: not promised, or nobody can know.
export async function areKept(storage = navigator.storage) {
  try { return await storage.persisted() === true; } catch { return false; }
}

/// Asks for that promise, and returns like `areKept`. Call it when the person
/// presses something that says what it is for: Firefox asks them. Others decide
/// by themselves, for instance by how often somebody comes here, so a `false` can
/// become a `true` another day.
export async function askToKeep(storage = navigator.storage) {
  if (await areKept(storage)) return true;
  try { return await storage.persist() === true; } catch { return false; }
}
