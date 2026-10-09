const APPLE_ORIGIN = "https://music.apple.com";
const IDMSA_ORIGIN = "https://idmsa.apple.com";

function appleHeaders(url, headers = {}) {
  const origin = url.includes("idmsa.apple.com") ? IDMSA_ORIGIN : APPLE_ORIGIN;
  return { ...headers, Origin: origin, Referer: `${origin}/` };
}

function installAppleHeaders(session) {
  session.webRequest.onBeforeSendHeaders({ urls: ["*://*.apple.com/*"] }, (d, cb) => {
    cb({ requestHeaders: appleHeaders(d.url, d.requestHeaders) });
  });
}

module.exports = { appleHeaders, installAppleHeaders, APPLE_ORIGIN };
