// Stands in for Mojang's account servers, to test servers with accounts on this computer without an account.
// For a server of your own only: nobody else's server asks this one.
//
// Usage: node accounts.mjs <port>, then start the server with online-mode=true and
//   -Dminecraft.api.discovery.host=http://127.0.0.1:<port>
// and the example: cargo run -p frost-net --example join <server port> <seconds> <port>
import { createSign, generateKeyPairSync } from 'node:crypto';
import { createServer } from 'node:http';

const keys = () => generateKeyPairSync('rsa', { modulusLength: 2048 });
const der = (key, type) => key.export({ format: 'der', type });
const mojang = keys();
const player = keys();
const id = Buffer.from('0123456789abcdef0123456789abcdef', 'hex');
const expires = Date.now() + 48 * 3600_000;
const time = Buffer.alloc(8);
time.writeBigInt64BE(BigInt(expires));
const signature = createSign('RSA-SHA1').update(Buffer.concat([id, time, der(player.publicKey, 'spki')])).sign(mojang.privateKey);
let joined;

// Minecraft 26.4 asks here first where everything is.
const here = `http://127.0.0.1:${process.argv[2]}`;
const endpoints = (places) => ({ endpoints: Object.fromEntries(Object.entries(places).map(([name, path]) => [name, { uri: here + path }])) });
const discovery = {
	environment: 'prod',
	product: 'minecraft',
	discovery: {
		authentication: endpoints({ getPublicKeys: '/publickeys', loginXbox: '/none' }),
		session: endpoints({ join: '/session/minecraft/join', verify: '/session/minecraft/hasJoined', getProfileById: '/none/{profileId}' }),
		profiles: endpoints({ getManyByName: '/none', getByName: '/none/{name}' }),
	},
};

createServer((request, response) => {
	let body = '';
	request.on('data', (part) => (body += part));
	request.on('end', () => {
		const url = new URL(request.url, 'http://here');
		const answer = (status, value) => response.writeHead(status).end(typeof value === 'string' ? value : value && JSON.stringify(value));
		console.log(request.method, request.url, body);
		if (url.pathname === '/') return answer(200, discovery);
		if (url.pathname === '/session/minecraft/join') {
			joined = JSON.parse(body);
			return answer(204);
		}
		if (url.pathname === '/session/minecraft/hasJoined') {
			if (joined?.serverId !== url.searchParams.get('serverId')) return answer(204);
			return answer(200, { id: id.toString('hex'), name: url.searchParams.get('username'), properties: [] });
		}
		if (url.pathname === '/publickeys') {
			const list = [{ publicKey: der(mojang.publicKey, 'spki').toString('base64') }];
			return answer(200, { profilePropertyKeys: list, playerCertificateKeys: list, authenticationKeys: list });
		}
		// What Mojang gives as /player/certificates, in a form that the example reads easily.
		if (url.pathname === '/key') {
			return answer(200, [der(player.privateKey, 'pkcs8').toString('hex'), signature.toString('hex'), expires].join('\n'));
		}
		answer(404);
	});
}).listen(Number(process.argv[2]), '127.0.0.1');
