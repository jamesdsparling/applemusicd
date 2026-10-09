const path = require("node:path");
const schema = require(path.join(__dirname, "..", "..", "..", "schema", "protocol.json"));

const codes = schema.errors;

class RpcError extends Error {
  constructor(code, message, data) {
    super(message);
    this.code = code;
    this.data = data;
  }
}

const notFound = (msg) => new RpcError(codes.not_found, msg);
const invalidParams = (msg) => new RpcError(codes.invalid_params, msg);

module.exports = { RpcError, codes, notFound, invalidParams };
