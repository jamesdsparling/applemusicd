const fs = require("node:fs");
const path = require("node:path");

function expiryOf(token) {
  try {
    const payload = JSON.parse(Buffer.from(token.split(".")[1], "base64url").toString());
    return payload.exp ?? null;
  } catch {
    return null;
  }
}

class TokenSource {
  constructor({ log = () => {} } = {}) {
    this.log = log;
    this.token = process.env.DEV_TOKEN || null;
  }

  async get() {
    if (!this.token) throw new Error("set DEV_TOKEN to an Apple Music developer token");
    return this.token;
  }

  refresh() {
    return this.get();
  }
}

// A checkout can have a token.js next to this file that gets the token in another way.
const local = path.join(__dirname, "token.js");
module.exports = fs.existsSync(local) ? require(local) : { TokenSource, expiryOf };
