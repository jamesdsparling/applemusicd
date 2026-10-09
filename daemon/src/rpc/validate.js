const path = require("node:path");
const Ajv2020 = require("ajv/dist/2020");

const schema = require(path.join(__dirname, "..", "..", "..", "schema", "protocol.json"));
const SCHEMA_ID = "applemusicd:protocol";

function createValidators() {
  const ajv = new Ajv2020({ strict: false, allErrors: true });
  for (const f of ["uint8", "uint32", "uint64", "int32", "int64", "double", "float"]) ajv.addFormat(f, true);
  ajv.addSchema({ ...schema, $id: SCHEMA_ID });
  const ptr = (...parts) => `${SCHEMA_ID}#/${parts.map((p) => p.replace(/~/g, "~0").replace(/\//g, "~1")).join("/")}`;
  const compile = (...parts) => ajv.compile({ $ref: ptr(...parts) });

  const methods = {};
  for (const name of Object.keys(schema.methods))
    methods[name] = { params: compile("methods", name, "params"), result: compile("methods", name, "result") };
  const notifications = {};
  for (const name of Object.keys(schema.notifications)) notifications[name] = compile("notifications", name, "params");

  const describe = (v) => ajv.errorsText(v.errors, { dataVar: "params" });
  return { methods, notifications, describe };
}

module.exports = { createValidators, schema };
