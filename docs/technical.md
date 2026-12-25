# Running several OpenVPN tunnels at once on Windows: the MultiVPN case

[Русский](technical.ru.md)

Technical article. It describes MultiVPN 0.5.2 with OpenVPN Community 2.7.

**Abstract.** An ordinary VPN client keeps one connection: to reach another network you have to disconnect from the first. MultiVPN keeps several tunnels up at the same time. Each one gets its own OpenVPN process with its own virtual adapter, keys and control channel, and the Windows routing table divides the traffic between them. This article covers the design of such a system, the OpenVPN protocol from handshake to packet format, how a tunnel is chosen for a packet, DNS, detection of lost connections, and the cases where tunnels get in each other's way.

**Keywords:** OpenVPN, VPN, TLS, encapsulation, routing, longest prefix match, split tunneling, DCO, NRPT, Windows.

## Contents

1. [The problem](#1-the-problem)
2. [Architecture](#2-architecture)
3. [The OpenVPN protocol](#3-the-openvpn-protocol)
4. [How traffic is divided between tunnels](#4-how-traffic-is-divided-between-tunnels)
5. [DNS with several tunnels](#5-dns-with-several-tunnels)
6. [Watching the connection and recovering](#6-watching-the-connection-and-recovering)
7. [Encryption in the Windows kernel (DCO)](#7-encryption-in-the-windows-kernel-dco)
8. [Security](#8-security)
9. [Checking it on your computer](#9-checking-it-on-your-computer)
10. [Limitations](#10-limitations)
11. [Conclusions](#11-conclusions)
12. [References](#12-references)

Addresses and names in the examples are made up.

## 1. The problem

Suppose one computer needs three private networks:

| Tunnel | Purpose | Network behind the tunnel | Computer's address in the tunnel |
| --- | --- | --- | --- |
| A | office | `10.50.0.0/24` | `10.20.30.77` |
| B | warehouse | `192.168.77.0/24` | `10.8.0.6` |
| C | lab | `172.20.0.0/16` | `10.9.0.14` |

Requirements:

- all three networks are available at once, without switching;
- ordinary internet access works as it does without a VPN;
- a failure of one tunnel does not affect the others;
- programs know nothing about the VPN and need no setup;
- the app does not need administrator rights.

A client `openvpn.exe` process serves one connection. So MultiVPN does not modify OpenVPN: it starts and supervises as many processes as there are tunnels.

## 2. Architecture

![Figure 1. Independent sessions, processes and adapters](tech/en/01-architecture.svg)

*Figure 1. Each tunnel has its own chain: session, process, adapter, encrypted stream.*

### 2.1. What is separate and what is shared

| Resource | Separate for each tunnel | Shared |
| --- | --- | --- |
| `openvpn.exe` process and its PID | yes | |
| TLS keys and data encryption keys | yes | |
| External UDP or TCP socket | yes | |
| Virtual adapter and IP address | yes | |
| Management port on `127.0.0.1` | yes | |
| `run` and `monitor` threads in the app | yes | |
| Windows routing table | | yes |
| Windows DNS rules | | yes |
| Physical internet line | | yes |

This gives the design its main property: tunnels are independent everywhere except routes, DNS and the shared line. All conflicts between them arise there.

Three levels of code are responsible for this:

- `Manager` in [session.rs](../src/session.rs) keeps a "profile → session" map. It will not connect a profile that is already active.
- `Session` runs one connection. The `run` thread starts the process and handles its messages, the `monitor` thread watches the connection.
- One more shared thread records samples from all tunnels once a second for the charts.

The state of each session has its own mutex, so a stuck tunnel does not block the others.

### 2.2. Starting a process without administrator rights

Only an administrator can create adapters and change routes in Windows. OpenVPN Interactive Service does that work, and the app talks to it through the named pipe `\\.\pipe\openvpn\service` ([service.rs](../src/service.rs)).

```mermaid
sequenceDiagram
    participant M as MultiVPN
    participant S as OpenVPN service
    participant O as openvpn.exe
    participant W as Windows
    M->>M: open a random port on 127.0.0.1
    M->>S: working folder, options, stdin (UTF-16)
    S->>S: check the user and the options
    S->>O: start as the user
    S-->>M: code 0x00000000 and the process PID
    O->>M: connect to the management port
    M->>M: does the PID on the other end match?
    O->>S: create an adapter, set the address, add routes
    S->>W: carry out with system rights
```

*Figure 2. Starting one tunnel. For the second and third everything repeats with another port and PID.*

An example reply from the service:

```text
0x00000000
0x00001a2b
Process ID
```

The first line means success, the second holds the PID in hexadecimal: `0x1a2b` = 6699.

### 2.3. The control channel

OpenVPN has a text management interface. MultiVPN uses it in reverse (`--management-client`): the app listens on a port and `openvpn.exe` connects to it. This has two advantages:

- ports do not clash, because Windows assigns a number to each tunnel;
- if the app crashes, `openvpn.exe` loses its control channel and exits. No orphaned tunnels are left behind.

A shortened example of the exchange (`→` is sent by MultiVPN, `←` by OpenVPN):

```text
← >HOLD:Waiting for hold release:0
→ state on
← SUCCESS: real-time state notification set to ON
→ log on all
← SUCCESS: real-time log notification set to ON
← ... log so far ...
← END
→ bytecount 1
← SUCCESS: bytecount interval changed
→ hold off
← SUCCESS: hold flag set to OFF
→ hold release
← SUCCESS: hold release succeeded
← >PASSWORD:Need 'Auth' username/password
→ username "Auth" "ivan"
→ password "Auth" "********"
← >STATE:1766690000,CONNECTED,SUCCESS,10.20.30.77,203.0.113.10,1194,,
← >BYTECOUNT:48213,17904
```

Commands go strictly one at a time: each waits for the reply to the previous one, because OpenVPN mixes up commands sent in a batch. `queue` and `awaiting` in [session.rs](../src/session.rs) take care of this.

### 2.4. Tunnel states

```mermaid
stateDiagram-v2
    [*] --> Connecting: connect
    Connecting --> Connected: STATE CONNECTED
    Connecting --> Failed: process exited before the first connection
    Connected --> Reconnecting: connection lost or restart
    Reconnecting --> Connected: connection restored
    Connecting --> Disconnecting: disconnect
    Connected --> Disconnecting: disconnect
    Reconnecting --> Disconnecting: disconnect
    Disconnecting --> Idle: process exited
    Failed --> Connecting: connect again
    Idle --> Connecting: connect again
```

*Figure 3. Session states. Each tunnel has its own instance of this state machine.*

The difference between `Failed` and `Reconnecting` is deliberate. If the process exited without ever connecting, the cause is usually in the profile or the key password, and retrying is pointless. If the tunnel has worked at least once, the app keeps restoring it until the user presses Disconnect.

## 3. The OpenVPN protocol

### 3.1. Two channels in one connection

Two kinds of packets travel over one UDP or TCP connection:

- **Control channel.** TLS handshake, certificate checks, password login, receiving settings. Over UDP, OpenVPN adds its own acknowledgements and retransmission, because TLS needs reliable delivery.
- **Data channel.** Encrypted IP packets from programs. There are no acknowledgements: if a lost packet matters, a protocol inside the tunnel, such as TCP, sends it again.

The first byte of a packet gives its type: the upper 5 bits hold the opcode, the lower 3 bits the key number.

| Opcode | Name | Purpose |
| --- | --- | --- |
| 7 | `P_CONTROL_HARD_RESET_CLIENT_V2` | the client starts a session |
| 8 | `P_CONTROL_HARD_RESET_SERVER_V2` | the server's reply |
| 10 | `P_CONTROL_HARD_RESET_CLIENT_V3` | session start with a tls-crypt-v2 key |
| 4 | `P_CONTROL_V1` | TLS data |
| 5 | `P_ACK_V1` | acknowledgement |
| 3 | `P_CONTROL_SOFT_RESET_V1` | scheduled key change |
| 9 | `P_DATA_V2` | data with the client number |

**Example.** The first byte of a packet is `0x48`, or `01001 000` in binary. Opcode 9, key number 0: this is a `P_DATA_V2` data packet. The byte `0x38` = `00111 000` means opcode 7, the start of a new session.

The key number lets keys change without stopping traffic: while the two sides switch to the new key, packets with the old number can still be decrypted.

### 3.2. Establishing a connection

```mermaid
sequenceDiagram
    participant C as Client
    participant S as VPN server
    C->>S: HARD_RESET_CLIENT (client session ID)
    S->>C: HARD_RESET_SERVER (server session ID)
    C->>S: TLS ClientHello
    S->>C: TLS ServerHello and server certificate
    C->>C: check the certificate against its own CA
    C->>S: client certificate, if required
    Note over C,S: control channel is encrypted with TLS
    C->>S: login, password, list of supported ciphers
    C->>S: PUSH_REQUEST
    S->>C: PUSH_REPLY (address, routes, DNS, cipher)
    C->>C: configure the adapter and routes
    Note over C,S: data channel: P_DATA_V2, AES-256-GCM
```

*Figure 4. From the first packet to a working tunnel. Acknowledgements are not shown.*

The interface shows these stages as `RESOLVE`, `WAIT`, `AUTH`, `GET_CONFIG`, `ASSIGN_IP`, `ADD_ROUTES`, `CONNECTED`.

### 3.3. Settings from the server

The server sends the client its parameters as one string:

```text
PUSH_REPLY,route 10.50.0.0 255.255.255.0,route-gateway 10.20.30.1,
topology subnet,dhcp-option DNS 10.50.0.5,ifconfig 10.20.30.77 255.255.255.0,
ping 10,ping-restart 60,peer-id 57,cipher AES-256-GCM
```

OpenVPN applies them itself. MultiVPN reads the same string from the log (`parse_push` in [net.rs](../src/net.rs)) to know which networks are taken. The server splits a long reply into several messages marked `push-continuation`, and the app puts them together.

| Parameter | Meaning | How MultiVPN uses it |
| --- | --- | --- |
| `route` | network behind the tunnel | display, overlap search |
| `ifconfig` | the computer's address in the tunnel | the tunnel's own network is searched too |
| `route-gateway` | gateway inside the tunnel | ping target |
| `ping` | interval of the server's signals | threshold for detecting a lost connection |
| `dhcp-option DNS` | name server | display |
| `redirect-gateway` | all internet traffic through the VPN | overlap search |

### 3.4. Packet format and overhead

![Figure 5. Encapsulation](tech/en/02-encapsulation.svg)

*Figure 5. The program's whole IP packet is encrypted and becomes the payload of a UDP packet.*

Fields of a `P_DATA_V2` packet with AES-256-GCM:

- **peer-id** tells the server which client the packet belongs to, even if the client's external address has changed;
- **packet-id** grows with every packet. It protects against replay of captured packets and is part of the initialization vector: 4 bytes of packet-id and 8 bytes derived from the keys;
- **the GCM tag** proves that the packet has not been altered.

Each packet of length *L* gains 52 bytes in UDP over IPv4, and at least 66 in TCP: the TCP header is 12 bytes longer, and a length field takes 2 more. The share of useful data is:

$$\eta = \frac{L}{L + H}, \quad H_{UDP} = 52, \quad H_{TCP} \ge 66$$

| Length of the program's packet | UDP | TCP |
| --- | --- | --- |
| 1400 bytes (file download) | 96.4% | 95.5% |
| 576 bytes | 91.7% | 89.7% |
| 100 bytes (voice, games) | 65.8% | 60.2% |

With the usual MTU of 1500, one outer UDP packet fits at most 1500 − 52 = 1448 bytes. The table is calculated from the packet format and is not a speed measurement.

### 3.5. UDP or TCP

| | UDP | TCP |
| --- | --- | --- |
| Lost packet | one packet is lost | all later packets wait for it to be resent |
| TCP inside the tunnel | works as usual | two levels of retransmission interfere |
| Strict networks | sometimes blocked | port 443 is usually open |
| Recommendation | the default choice | if UDP does not get through |

With TCP inside TCP, both levels notice a loss: the outer one resends the packet, and so does the inner one when no reply arrives. On a lossy line the speed drops sharply. Tunnels can use different protocols: A over UDP and B over TCP work side by side without restrictions.

## 4. How traffic is divided between tunnels

### 4.1. The longest prefix rule

MultiVPN does not pass traffic through itself and does not choose the tunnel. Windows does that for every outgoing packet.

![Figure 6. Choosing a tunnel](tech/en/03-routing.svg)

*Figure 6. The destination address determines the adapter, and with it the tunnel.*

Of all routes that match an address, Windows takes the most specific one, the one with the longest prefix. If prefixes are equal, the lower metric wins: the sum of the route metric and the interface metric.

**Example.** A program opens `10.50.0.5`. Two routes match:

```text
0.0.0.0/0       → Wi-Fi        prefix length 0
10.50.0.0/24    → adapter A    prefix length 24   ← chosen
```

Checking by hand: the `/24` mask is `255.255.255.0`, and `10.50.0.5 AND 255.255.255.0 = 10.50.0.0`. That matches the route's network, so the packet goes into tunnel A.

### 4.2. The path of one packet

1. A browser sends a request to `10.50.0.5`.
2. Windows finds the route `10.50.0.0/24` and hands the packet to adapter A. The source address is `10.20.30.77`.
3. OpenVPN encrypts the packet with tunnel A's key and wraps it in UDP addressed to the server, `203.0.113.10:1194`.
4. This new packet goes through the routing table again. Only `0.0.0.0/0` matches `203.0.113.10`, so it leaves through Wi-Fi.
5. Server A decrypts it and passes it to the office network.

Every packet goes through the routing table twice: before and after encryption. The second pass matters for section 4.4.

### 4.3. Split and full tunnels

**A split tunnel** takes only its own networks. There can be any number of them as long as the networks do not overlap.

**A full tunnel** takes all internet traffic. The server sends `redirect-gateway def1`, and OpenVPN adds three routes:

```text
0.0.0.0/1         → tunnel        half of all addresses
128.0.0.0/1       → tunnel        the other half
203.0.113.10/32   → Wi-Fi         the VPN server itself, to avoid a loop
```

Two `/1` routes are more specific than `0.0.0.0/0`, so the old route need not be deleted: it takes effect again after disconnecting.

The networks of other tunnels stay available, because `/24` is more specific than `/1`. Two full tunnels at once make no sense, though: their routes are identical, and traffic will go into only one. The "VPN networks only" setting turns a full tunnel into a split one. It adds `--pull-filter ignore "redirect-gateway"`, so the command sent by the server is not carried out.

### 4.4. A tunnel inside a tunnel

![Figure 7. Split and nested tunnels](tech/en/04-nested.svg)

*Figure 7. If tunnel A is full, tunnel B's encrypted packets go through it too.*

Tunnel A creates a `/32` bypass only for its own server. Server B's address falls under `0.0.0.0/1` or `128.0.0.0/1`, so on the second pass through the routing table B's packets are wrapped in A. This works, but:

- overhead doubles to 104 bytes;
- B can be no faster than A;
- losing A also breaks B.

If B is already connected when A is turned on, the path to server B changes. MultiVPN sees this as a network change and restarts B once, now through A.

### 4.5. Overlapping addresses

![Figure 8. Overlapping addresses](tech/en/06-overlap.svg)

*Figure 8. The same network in two tunnels: only one is reachable.*

MultiVPN compares the networks of all connected tunnels pair by pair. Two networks with prefixes *p₁* and *p₂* overlap if their first *min(p₁, p₂)* bits are the same:

$$\mathrm{net}(a_1, m) = \mathrm{net}(a_2, m), \quad m = \min(p_1, p_2)$$

| Tunnel A's network | Tunnel B's network | Result |
| --- | --- | --- |
| `10.50.0.0/24` | `192.168.77.0/24` | no overlap |
| `10.0.0.0/8` | `10.50.0.0/24` | overlap: `10.50.0.x` goes to B, the rest to A |
| `192.168.1.0/24` | `192.168.1.0/24` | overlap: the metric decides |
| all internet | `10.50.0.0/24` | not a conflict: this is intended |
| all internet | all internet | conflict |

The app warns about an overlap but does not fix it. The reliable solution is up to the administrator: change the addresses of one network or set up address translation on the server.

## 5. DNS with several tunnels

A route is chosen by IP address, but programs usually know a name. If the wrong DNS server is asked, the address will not be found even when the route is fine.

OpenVPN 2.7 configures DNS in Windows in two ways:

- `dhcp-option DNS` assigns a name server to the tunnel's adapter;
- `dns server` creates an NRPT (Name Resolution Policy Table) rule. The rule can list the domains this server handles.

The second way is better for several tunnels. Example settings for two OpenVPN servers:

```text
# server A
push "dns server 1 address 10.50.0.5"
push "dns server 1 resolve-domains office.example"

# server B
push "dns server 1 address 192.168.77.2"
push "dns server 1 resolve-domains warehouse.example"
```

Now `crm.office.example` is looked up at `10.50.0.5`, `stock.warehouse.example` at `192.168.77.2`, and all other names at the ordinary DNS server.

Without `resolve-domains` a rule applies to all names at once. If two servers are set up that way, their rules compete. MultiVPN shows the DNS servers of each network but does not detect such conflicts.

## 6. Watching the connection and recovering

### 6.1. When a tunnel counts as lost

UDP does not report a lost connection: packets simply stop arriving. OpenVPN waits for `ping-restart`, often 60 seconds. MultiVPN checks each tunnel every 2 seconds (`Watch` in [health.rs](../src/health.rs)) and restarts it sooner.

| Sign | Condition |
| --- | --- |
| The computer was asleep | more than 20 s passed between checks |
| No network | no path to the server in two checks in a row |
| Another network | the local address on the path to the server changed |
| The server is silent | no data for longer than 2·*k* + 3 s, where *k* is the server's `ping` |
| The gateway is silent | it used to answer pings, 4 misses in a row, 12 s without data |

![Figure 9. Time to detect a lost connection](tech/en/05-detection.svg)

*Figure 9. A server set to `keepalive 10 60` has gone silent. Calculated from the conditions in the code.*

The last rule applies only if the gateway answered before. Many servers never answer pings, and that is no reason to drop a working connection.

The path to the server is checked without sending packets: `connect()` on a UDP socket only asks Windows to choose a route and reports the local address.

### 6.2. Restarting

There are two levels of recovery:

1. **Soft.** The process is alive. MultiVPN sends `signal SIGUSR1`, and OpenVPN connects again. Attempts are 2–10 seconds apart.
2. **Full.** The process has exited or hung. MultiVPN starts a new one with a growing pause: 2, 2, 4, 8, 16, then 30 seconds. After a successful connection the count starts over.

The password you entered stays in memory for the session, so it is not asked for again. Restarting does not affect the other tunnels.

### 6.3. Measuring latency

Not every gateway answers pings, so targets are tried in order. The app moves to the next one after three unanswered attempts.

```mermaid
flowchart LR
    A[Gateway inside the tunnel] -->|no reply 3 times| B[VPN server]
    B -->|no reply 3 times| C[Farthest responding node on the way to the server]
    C -->|no reply 3 times| D[Latency is not shown]
```

*Figure 10. Choosing the target for measuring latency.*

Only the first option measures the path through the tunnel. The others show the latency of the line, and the interface says so. Pings are sent from the address of a particular tunnel, so measurements of different tunnels do not mix.

## 7. Encryption in the Windows kernel (DCO)

In normal mode every packet passes through the `openvpn.exe` process: kernel → process → kernel. DCO (Data Channel Offload) moves encryption into a driver, and the data never leaves the kernel. The process handles only the control channel.

| | Normal mode | DCO |
| --- | --- | --- |
| Where data is encrypted | `openvpn.exe` | `ovpn-dco` driver |
| Adapter driver | `tap-windows6` | `ovpn-dco` |
| Ciphers | all that OpenVPN supports | AES-GCM, plus ChaCha20-Poly1305 on newer Windows |

OpenVPN 2.7 chooses DCO itself if the profile's options allow it. Things that prevent it include an old cipher in `data-ciphers` or `data-ciphers-fallback`, and compression.

MultiVPN's fast mode adds to this choice:

1. On the first connection the app remembers the negotiated cipher.
2. If it is AES-GCM, on the next connection the app no longer adds the old `cipher` from the profile to the offered list, so that it does not prevent DCO. A `data-ciphers` list written in the profile is left alone.
3. Before that it reserves a free driver adapter (`Claim` in [session.rs](../src/session.rs)). Without the reservation, two tunnels started at the same moment would count on the same adapter.
4. If connecting this way fails, the same session continues in normal mode, with `--disable-dco`.

If fast mode is turned off in the settings, `--disable-dco` is always added. On the first connection, while the cipher is unknown, OpenVPN chooses the mode itself.

The network's page shows the mode in use. It is taken from the OpenVPN log, not from the setting.

## 8. Security

- **Rights.** The app and `openvpn.exe` run as the user. Only the OpenVPN service has elevated rights.
- **Checking the other end.** Any program could manage to connect to the management port and receive the password. So MultiVPN finds the PID of the process at the other end and compares it with the PID from the service. A foreign connection is closed.
- **Passwords.** They are kept in Windows Credential Manager, and only with the user's consent.
- **Command injection.** Line breaks are removed from the login and password, and quotes and backslashes are escaped. Otherwise part of a password could become a separate OpenVPN command.
- **Access between networks.** The computer is connected to several private networks at once. By default Windows will not forward packets between them, but malware on the computer would see them all. An organization's rules may forbid working this way, so check with the administrator.
- **The same certificate.** If two profiles use one certificate on one server, a server without `duplicate-cn` drops the first connection when the second appears. MultiVPN warns about this.

## 9. Checking it on your computer

Connect two networks and run these commands in PowerShell with your own addresses.

Which adapter a packet will use:

```powershell
Find-NetRoute -RemoteIPAddress 10.50.0.5 | Select-Object InterfaceAlias, IPAddress, DestinationPrefix, NextHop
```

How many OpenVPN processes are running:

```powershell
Get-Process openvpn | Select-Object Id, StartTime
```

IPv4 routes, most specific first:

```powershell
Get-NetRoute -AddressFamily IPv4 | Sort-Object { [int]($_.DestinationPrefix -split '/')[1] } -Descending | Format-Table DestinationPrefix, InterfaceAlias, NextHop, RouteMetric, InterfaceMetric
```

DNS rules:

```powershell
Get-DnsClientNrptRule | Select-Object Namespace, NameServers
```

The core can run without a window. This command connects two profiles for 60 seconds and prints the state changes:

```powershell
cargo run --example connect -- 60 Office Warehouse
```

The rules from sections 3.3, 4.5 and 6.1 are covered by tests in `net.rs` and `health.rs`:

```powershell
cargo test --lib
```

## 10. Limitations

These follow from the approach itself:

- two networks with the same addresses cannot be reached at the same time;
- only one tunnel can take all internet traffic;
- all tunnels share one line: their speeds do not add up.

These apply to the current version of MultiVPN:

- overlaps are searched for only among the IPv4 networks of connected tunnels. IPv6 and a clash with the home network are not checked;
- DNS conflicts are not detected.

Release 0.5.1 and earlier had three more faults, fixed in 0.5.2:

- when the server sent a long list of settings in several `PUSH_REPLY` messages, only the networks from the last one were remembered. The overlap search could be incomplete;
- fast mode did not turn on for profiles with an old cipher, such as `cipher AES-256-CBC`, and no `data-ciphers` line;
- turning fast mode off did not disable DCO.

## 11. Conclusions

1. Several OpenVPN tunnels work at the same time if each has its own process and adapter. Neither the protocol nor the servers need to change.
2. Windows chooses the tunnel for a packet by the most specific route. So programs need no setup, and the app does not affect transfer speed.
3. Sessions are isolated, while the routing table, DNS and the line are shared. That is where to look if tunnels interfere with each other.
4. The best setup is split tunnels with addresses that do not overlap, UDP, AES-GCM, and domains in the DNS settings.
5. Frequent outside checks cut the time to detect a lost connection with `keepalive 10 60` from 60 to about 24 seconds.

## 12. References

1. OpenVPN Inc. [OpenVPN Wire Protocol](https://github.com/OpenVPN/openvpn-rfc), a draft description of the protocol.
2. OpenVPN 2.7. [Release notes](https://github.com/OpenVPN/openvpn/blob/v2.7.0/Changes.rst): adapters on demand, NRPT, DCO.
3. OpenVPN 2.7. [Interactive Service Notes](https://github.com/OpenVPN/openvpn/blob/v2.7.0/doc/interactive-service-notes.rst).
4. OpenVPN 2.7. [Management Interface Notes](https://github.com/OpenVPN/openvpn/blob/v2.7.0/doc/management-notes.txt).
5. OpenVPN 2.7. [Cipher Negotiation](https://github.com/OpenVPN/openvpn/blob/v2.7.0/doc/man-sections/cipher-negotiation.rst).
6. OpenVPN 2.7. Source code: [ssl_pkt.h](https://github.com/OpenVPN/openvpn/blob/v2.7.0/src/openvpn/ssl_pkt.h), [route.c](https://github.com/OpenVPN/openvpn/blob/v2.7.0/src/openvpn/route.c), [dco.c](https://github.com/OpenVPN/openvpn/blob/v2.7.0/src/openvpn/dco.c), [push.c](https://github.com/OpenVPN/openvpn/blob/v2.7.0/src/openvpn/push.c).
7. RFC 8446. [The Transport Layer Security (TLS) Protocol Version 1.3](https://www.rfc-editor.org/rfc/rfc8446).
8. RFC 4632. [Classless Inter-domain Routing (CIDR)](https://www.rfc-editor.org/rfc/rfc4632).
9. RFC 5116. [An Interface and Algorithms for Authenticated Encryption](https://www.rfc-editor.org/rfc/rfc5116).
10. Source code of [MultiVPN](https://github.com/EvhenKorolov/multivpn).
