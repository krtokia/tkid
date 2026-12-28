function bytes(s) {
  return Uint8Array.from(atob(s.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0))
}
function encode(buffer) {
  return btoa(String.fromCharCode(...new Uint8Array(buffer)))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '')
}

export async function interact(options, create, conditional, signal) {
  const publicKey = options.publicKey
  publicKey.challenge = bytes(publicKey.challenge)
  if (create) publicKey.user.id = bytes(publicKey.user.id)
  for (const item of publicKey.allowCredentials ?? publicKey.excludeCredentials ?? []) {
    item.id = bytes(item.id)
  }
  const credential = create
    ? await navigator.credentials.create({ publicKey, signal })
    : await navigator.credentials.get({
        publicKey,
        signal,
        ...(conditional && { mediation: 'conditional' }),
      })
  const response = {}
  for (const key of [
    'clientDataJSON',
    'attestationObject',
    'authenticatorData',
    'signature',
    'userHandle',
  ]) {
    if (credential.response[key]) response[key] = encode(credential.response[key])
  }
  return {
    id: options.id,
    credential: {
      id: credential.id,
      rawId: encode(credential.rawId),
      type: credential.type,
      response,
      extensions: credential.getClientExtensionResults(),
    },
  }
}
