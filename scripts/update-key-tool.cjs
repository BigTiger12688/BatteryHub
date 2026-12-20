// Only called by update-keys.ps1 with anonymous binary pipes.
const crypto = require('node:crypto')
const fs = require('node:fs')
const [action, file, pubFile] = process.argv.slice(2)
if (action === 'verify') {
  const publicHex = fs.readFileSync(pubFile, 'ascii').trim()
  if (!/^[0-9a-f]{64}$/i.test(publicHex)) throw new Error('Invalid public key')
  const pub = crypto.createPublicKey({
    key: Buffer.from('302a300506032b6570032100' + publicHex, 'hex'),
    format: 'der', type: 'spki',
  })
  if (!crypto.verify(null, fs.readFileSync(file), pub, fs.readFileSync(file + '.sig'))) {
    throw new Error('Invalid detached signature')
  }
  process.exit(0)
}
if (process.stdout.isTTY || process.stdin.isTTY || fs.fstatSync(1).isFile()) {
  throw new Error('Key operations require redirected pipes.')
}
if (action === 'generate') {
  const { privateKey } = crypto.generateKeyPairSync('ed25519')
  const der = privateKey.export({ format: 'der', type: 'pkcs8' })
  process.stdout.write(der, () => der.fill(0))
} else {
  const der = fs.readFileSync(0)
  const key = crypto.createPrivateKey({ key: der, format: 'der', type: 'pkcs8' })
  der.fill(0)
  if (key.asymmetricKeyType !== 'ed25519') throw new Error('Expected Ed25519')
  const pub = crypto.createPublicKey(key)
  if (action === 'public') {
    process.stdout.write(pub.export({ format: 'der', type: 'spki' }))
  } else if (action === 'sign') {
    const data = fs.readFileSync(file)
    const signature = crypto.sign(null, data, key)
    if (!crypto.verify(null, data, pub, signature)) throw new Error('Signature self-test failed')
    process.stdout.write(signature)
  } else {
    throw new Error('Unsupported key operation')
  }
}
