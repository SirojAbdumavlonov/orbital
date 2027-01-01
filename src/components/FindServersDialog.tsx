import { Plus } from "lucide-react";
import { useEffect, useState } from "react";
import { api, asApiError, FoundServer } from "../lib/api";
import { savedAs } from "../lib/findServers";
import { isSsh, useStore, useStoreKeys } from "../store";
import { Modal, Skeleton } from "./ui";

/** Where servers were looked for: this computer's Tailscale, or one connected Proxmox server. */
interface Source {
  key: string;
  title: string;
  /** The Proxmox server, which is also the way to its guests. */
  via: string | null;
  servers: FoundServer[];
  /** Said in place of an empty list. */
  note: string | null;
}

async function askTailscale(): Promise<Source> {
  const base = { key: "tailscale", title: "Tailscale", via: null, servers: [] as FoundServer[] };
  try {
    const t = await api.tailnetServers();
    const note = !t.installed ? "Tailscale isn't installed on this computer." : !t.running ? "Tailscale is off or signed out. Turn it on, then look again." : t.servers.length ? null : "No other servers in your Tailscale network.";
    return { ...base, servers: t.running ? t.servers : [], note };
  } catch (e) {
    return { ...base, note: asApiError(e).message };
  }
}

/** Find my servers: each one found opens "Add server" with its name, address and way in filled in. */
export function FindServersDialog() {
  const { findingServers, setFindingServers, setEditing, editing, profiles } = useStoreKeys("findingServers", "setFindingServers", "setEditing", "editing", "profiles");
  const [sources, setSources] = useState<Source[] | null>(null);
  const [round, setRound] = useState(0);

  useEffect(() => {
    if (!findingServers) return;
    let gone = false;
    setSources(null);
    const connected = Object.values(useStore.getState().sessions).filter((s) => isSsh(s) && !s.lost);
    const guests = connected.map(async (s): Promise<Source | null> => {
      const servers = await api.proxmoxGuests(s.info.id).catch(() => null);
      return servers && { key: s.info.id, title: `Proxmox: ${s.profile.name}`, via: s.profile.id, servers, note: servers.length ? null : "No virtual machines or containers there." };
    });
    void Promise.all([askTailscale(), ...guests]).then((all) => { if (!gone) setSources(all.filter((x) => x !== null)); });
    return () => { gone = true; };
  }, [findingServers, round]);

  // While "Add server" is open this one waits behind it, and is there again for the next server.
  const connecting = useStore((x) => Object.values(x.connecting).some(Boolean));
  useEffect(() => { if (findingServers && connecting) setFindingServers(false); }, [connecting]);
  if (!findingServers || editing) return null;
  const close = () => setFindingServers(false);
  const add = (f: FoundServer, via: string | null) => setEditing("new", { name: f.name, host: f.host!, jumpProfileId: via });

  return (
    <Modal
      title="Find my servers"
      subtitle="Orbital asks Tailscale on this computer, and every connected server that runs Proxmox. It needs no key, and saves nothing until you add a server."
      onClose={close}
      footer={<><button className="btn" disabled={!sources} onClick={() => setRound((n) => n + 1)}>Look again</button><button className="btn primary" onClick={close}>Done</button></>}
    >
      {!sources && <Skeleton rows={3} />}
      {sources?.map((s) => (
        <section key={s.key}>
          <b>{s.title}</b>
          {s.note && <p className="faint">{s.note}</p>}
          <div className="found-list">
            {s.servers.map((f) => {
              const saved = savedAs(f, profiles, s.via);
              return (
                <div className="found-row" key={`${f.name} ${f.host} ${f.detail}`}>
                  <span className={`dot ${f.online ? "live" : ""}`} title={f.online ? "Online" : "Offline"} aria-label={f.online ? "Online" : "Offline"} />
                  <div className="grow">
                    <div data-no-i18n>{f.name}</div>
                    <div className="faint"><span className="mono" data-no-i18n>{f.host ?? ""}</span>{f.host ? " · " : ""}<span data-no-i18n>{f.detail}</span></div>
                  </div>
                  {saved ? <span className="faint">Already added</span>
                    : f.host ? <button className="btn" onClick={() => add(f, s.via)}><Plus size={13} /> Add</button>
                    : <span className="faint" title="A virtual machine tells its address only while it runs with the QEMU guest agent installed">No address</span>}
                </div>
              );
            })}
          </div>
        </section>
      ))}
      {sources && !sources.some((s) => s.via) && <p className="faint">To find the machines on a Proxmox server, connect to it first, then look again.</p>}
    </Modal>
  );
}
