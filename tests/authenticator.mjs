// Minimal test authenticator, ES256, none attestation, resident credential.
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
const hash = (data) => createHash('sha256').update(data).digest()
const encode = (data) => data.toString('base64url')
const decode = (s) => Buffer.from(s, 'base64url')
const hex = (s) => Buffer.from(s, 'hex')

export class Authenticator {
  constructor(origin) {
    this.origin = origin
    this.raw = randomBytes(32)
    this.keys = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
  }
  respond(
    { id, publicKey: p },
    { origin = this.origin, rp, count = 0, uv = true, handle, crossOrigin = false } = {},
  ) {
    const create = !!p.user
    if (create) this.handle = p.user.id
    const client = Buffer.from(
      JSON.stringify({
        type: create ? 'webauthn.create' : 'webauthn.get',
        challenge: p.challenge,
        origin,
        crossOrigin,
      }),
    )
    const response = { clientDataJSON: encode(client) }
    const flags = Buffer.alloc(5)
    flags[0] = 1 | (uv ? 4 : 0) | (create ? 64 : 0)
    flags.writeUInt32BE(count, 1)
    const auth = Buffer.concat([hash(rp ?? p.rp?.id ?? p.rpId), flags])
    if (create) {
      const { x, y } = this.keys.publicKey.export({ format: 'jwk' })
      // COSE EC2, alg ES256, curve P-256, x and y.
      const cose = Buffer.concat([hex('a5010203262001215820'), decode(x), hex('225820'), decode(y)])
      const data = Buffer.concat([auth, Buffer.alloc(16), hex('0020'), this.raw, cose])
      // CBOR {fmt: "none", attStmt: {}, authData: bytes}
      response.attestationObject = encode(
        Buffer.concat([
          hex('a363666d74646e6f6e656761747453746d74a068617574684461746158'),
          Buffer.from([data.length]),
          data,
        ]),
      )
    } else {
      response.authenticatorData = encode(auth)
      response.signature = encode(
        sign('sha256', Buffer.concat([auth, hash(client)]), this.keys.privateKey),
      )
      if (handle !== null) response.userHandle = handle ?? this.handle
    }
    return {
      id,
      credential: {
        id: encode(this.raw),
        rawId: encode(this.raw),
        type: 'public-key',
        response,
        extensions: {},
      },
    }
  }
}
