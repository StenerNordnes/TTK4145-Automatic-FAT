use crate::protocol::ElevatorId;
use anyhow::{Context, Result};
use bollard::Docker;
use bollard::errors::Error::DockerResponseServerError;
use bollard::exec::StartExecResults;
use bollard::models::ExecConfig;
use bollard::models::{NetworkConnectRequest, NetworkDisconnectRequest};
use bollard::plugin::{ContainerSummary, EndpointSettings};
use bollard::query_parameters::{
    KillContainerOptionsBuilder, ListContainersOptionsBuilder, RestartContainerOptionsBuilder,
    StartContainerOptions,
};
use futures::StreamExt;
use futures::future::try_join_all;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::Mutex;

const LOSS_SCRIPT: &str = include_str!("../docker/packet-loss.sh");

/// Get [`crate::protocol::ElevatorId`] from the container compose service label
fn elevator_id(c: &ContainerSummary) -> Option<ElevatorId> {
    c.labels
        .as_ref()?
        .get("com.docker.compose.service")?
        .strip_prefix("elevator-")?
        .parse::<u8>()
        .ok()?
        // Subtract as the elevators are 0-indexed
        .checked_sub(1)
        .map(ElevatorId)
}

#[derive(Clone, Debug)]
pub struct ElevatorNetwork {
    docker: Docker,
    /// Container ID for each elevator.
    containers: HashMap<ElevatorId, String>,
    /// Network name for the elevator applications network `{PROJECT_NAME}_elevator_net`
    network: String,
    /// Elevators the orchestrator has taken down
    expected_down: Arc<Mutex<HashSet<ElevatorId>>>,
    /// Current packetloss settings on every elevator on the network. Used to reapply settings after restarts
    current_packetloss: Arc<Mutex<u8>>,
}

impl ElevatorNetwork {
    pub async fn new(project: &str) -> Result<Self> {
        let docker = Docker::connect_with_unix_defaults()?;

        // Filter by project. The docker socket sees every stack on the host.
        // Necessary when several compose stacks run on the same host
        let filters = HashMap::from([(
            "label",
            vec![format!("com.docker.compose.project={project}")],
        )]);

        let found = docker
            .list_containers(Some(
                ListContainersOptionsBuilder::new()
                    .filters(&filters)
                    .build(),
            ))
            .await?;

        let container_id_map: HashMap<ElevatorId, String> = found
            .iter()
            .filter_map(|c| Some((elevator_id(c)?, c.id.clone()?)))
            .collect();

        anyhow::ensure!(
            !container_id_map.is_empty(),
            "no elevator containers in project '{project}'"
        );

        let network = found
            .iter()
            .filter_map(|c| c.network_settings.as_ref()?.networks.as_ref())
            .flat_map(|n| n.keys())
            .find(|k| k.ends_with("_elevator_net"))
            .cloned()
            .context("no *_elevator_net attached to the elevator containers")?;

        Ok(Self {
            docker,
            containers: container_id_map,
            network,
            expected_down: Arc::new(Mutex::new(HashSet::new())),
            current_packetloss: Arc::new(Mutex::new(0)),
        })
    }

    /// Get container ID from [`crate::protocol::ElevatorId`]
    fn container_id(&self, id: ElevatorId) -> Result<&str> {
        self.containers
            .get(&id)
            .map(String::as_str)
            .with_context(|| format!("no container for {id:?}"))
    }

    pub async fn is_expected_down(&self, id: &ElevatorId) -> bool {
        self.expected_down.lock().await.contains(id)
    }

    /// Clear set of IDs currently expected to be down due to deliberate killing of container
    pub async fn clear_expected_down(&self) {
        self.expected_down.lock().await.clear();
    }

    /// Connect/disconnect an elevator from the `*_elevator_net` network
    pub async fn set_connected(&self, id: &ElevatorId, connected: bool) -> Result<()> {
        let container = self.container_id(*id)?;

        let result = if connected {
            let request = NetworkConnectRequest {
                container: container.to_string(),
                endpoint_config: Some(EndpointSettings {
                    gw_priority: Some(1),
                    ..Default::default()
                }),
            };

            self.docker.connect_network(&self.network, request).await
        } else {
            let request = NetworkDisconnectRequest {
                container: container.to_string(),
                force: Some(false),
            };

            self.docker.disconnect_network(&self.network, request).await
        };

        match result {
            Ok(()) => Ok(()),
            // Do not return error if container is already connected/disconnected
            Err(DockerResponseServerError {
                status_code,
                message,
            }) if (status_code == 403 && message.contains("already exists in network"))
                || (status_code == 500 && message.contains("is not connected to network")) =>
            {
                Ok(())
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Apply packet loss to every elevator interface on the `*_elevator_net` network
    pub async fn set_packet_loss_all(&self, percent: u8) -> Result<()> {
        let commands = self
            .containers
            .values()
            .map(|cid| self.apply_packet_loss(cid, percent));

        try_join_all(commands).await?;

        let mut curr_packetloss = self.current_packetloss.lock().await;
        *curr_packetloss = percent;
        Ok(())
    }

    /// Apply packet loss to the interface on the `*_elevator_net` network for a single elevator `container_id`
    async fn apply_packet_loss(&self, container_id: &str, percent: u8) -> Result<()> {
        let ip = self.peer_ip(container_id).await?;
        self.docker_command(
            container_id,
            &[LOSS_SCRIPT, "packet-loss", &percent.to_string(), &ip],
        )
        .await
    }

    /// Kill or start elevator container
    pub async fn set_elevator_alive(&self, id: &ElevatorId, alive: bool) -> Result<()> {
        let container_id = self.container_id(*id)?;

        if alive {
            let options = StartContainerOptions::default();
            match self
                .docker
                .start_container(container_id, Some(options))
                .await
            {
                // Status code 304 indicates that the container is already started
                Ok(())
                | Err(DockerResponseServerError {
                    status_code: 304, ..
                }) => {
                    // Reapply packetloss on start
                    let packet_loss = *self.current_packetloss.lock().await;
                    if packet_loss > 0 {
                        self.apply_packet_loss(container_id, packet_loss).await?;
                    }
                }
                Err(e) => return Err(e.into()),
            }
            self.expected_down.lock().await.remove(id);
        } else {
            self.expected_down.lock().await.insert(*id);
            // SIGKILL container to kill immediately
            let options = KillContainerOptionsBuilder::new().signal("SIGKILL").build();
            match self
                .docker
                .kill_container(container_id, Some(options))
                .await
            {
                Ok(()) => {}
                // Status code 304/409 indicates that the container has already stopped or is not running
                Err(DockerResponseServerError { status_code, .. })
                    if status_code == 409 || status_code == 304 => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    /// Restart elevator container
    pub async fn restart_elevator(&self, id: &ElevatorId) -> Result<()> {
        let container = self.container_id(*id)?;
        let options = RestartContainerOptionsBuilder::new()
            // Kill immediately
            .signal("SIGKILL")
            .build();
        self.docker
            .restart_container(container, Some(options))
            .await?;
        Ok(())
    }

    /// Extract the ip of `container_id` on the network `self.network`.
    async fn peer_ip(&self, container_id: &str) -> Result<String> {
        self.docker
            .inspect_container(container_id, None)
            .await?
            .network_settings
            .and_then(|ns| ns.networks)
            .and_then(|mut n| n.remove(&self.network))
            .and_then(|e| e.ip_address)
            .filter(|ip| !ip.is_empty())
            .context("elevator is not attached to the elevator network")
    }

    /// Run `sh -c` with `args` in a container `container_id`
    async fn docker_command(&self, container_id: &str, args: &[&str]) -> Result<()> {
        let exec = self
            .docker
            .create_exec(
                container_id,
                ExecConfig {
                    cmd: Some(
                        ["sh", "-c"]
                            .into_iter()
                            .chain(args.iter().copied())
                            .map(String::from)
                            .collect(),
                    ),
                    privileged: Some(true),
                    user: Some("root".into()),
                    attach_stdout: Some(true),
                    attach_stderr: Some(true),
                    ..Default::default()
                },
            )
            .await?;

        let mut log = String::new();

        if let StartExecResults::Attached { mut output, .. } =
            self.docker.start_exec(&exec.id, None).await?
        {
            // start_exec does not wait for command completion so drain the output before checking the exit_code
            while let Some(chunk) = output.next().await {
                log.push_str(&chunk?.to_string());
            }
        }

        let status = self.docker.inspect_exec(&exec.id).await?;
        anyhow::ensure!(
            status.exit_code == Some(0),
            "exec in {container_id} failed with {:?}: {}",
            status.exit_code,
            log.trim()
        );
        Ok(())
    }
}
