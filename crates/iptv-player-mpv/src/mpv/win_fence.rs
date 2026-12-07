//! GPU fences that order ANGLE's Direct3D device and the devices NSH draws
//! with, normally all on one GPU, so the UI thread does not wait for frames.
//!
//! Each direction has its own fence. `ready` holds a device that draws a frame
//! until ANGLE has finished it. A host's `released` holds ANGLE from drawing
//! into a buffer again until that host has finished reading it.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use nsh_platform_windows::windows;
use windows::Win32::{
    Foundation::{GENERIC_ALL, HANDLE},
    Graphics::Direct3D11::{
        D3D11_FENCE_FLAG_SHARED, ID3D11Device, ID3D11Device5, ID3D11DeviceContext4, ID3D11Fence,
    },
};
use windows::core::{Error, Interface, Result};

/// A device that draws the frames.
struct Host {
    device: ID3D11Device,
    context: ID3D11DeviceContext4,
    /// [`Fences::ready`] on this device, and the last frame it waits for.
    ready: ID3D11Fence,
    waits_for: u64,
    /// One fence, as this device and as ANGLE's know it.
    released: ID3D11Fence,
    released_on_angle: ID3D11Fence,
    releases: u64,
}

pub struct Fences {
    device: ID3D11Device5,
    context: ID3D11DeviceContext4,
    ready: ID3D11Fence,
    ready_handle: OwnedHandle,
    frames: u64,
    hosts: Vec<Host>,
}

impl Fences {
    /// Fails before Windows 10 1703 and on drivers without fences.
    pub fn new(angle: &ID3D11Device) -> Result<Self> {
        let device: ID3D11Device5 = angle.cast()?;
        let (ready, ready_handle) = shared_fence(&device)?;
        Ok(Self {
            context: immediate_context(angle)?,
            device,
            ready,
            ready_handle,
            frames: 0,
            hosts: Vec::new(),
        })
    }

    /// Before ANGLE draws into the oldest of its three buffers. Hosts last read
    /// that buffer before the previous call, whose signal ANGLE waits for.
    pub fn reuse_oldest(&mut self) -> Result<()> {
        // SAFETY: a live device.
        self.hosts
            .retain(|host| unsafe { host.device.GetDeviceRemovedReason() }.is_ok());
        for host in &mut self.hosts {
            // SAFETY: live contexts used on the UI thread, each with its own
            // device's fence. The awaited signal was flushed when it was made.
            unsafe {
                if host.releases > 0 {
                    self.context.Wait(&host.released_on_angle, host.releases)?;
                }
                host.context.Signal(&host.released, host.releases + 1)?;
                host.context.Flush();
            }
            host.releases += 1;
        }
        Ok(())
    }

    /// After ANGLE's commands for a frame were flushed.
    pub fn frame_drawn(&mut self) -> Result<()> {
        // SAFETY: ANGLE's live context and a fence of its device.
        unsafe {
            self.context.Signal(&self.ready, self.frames + 1)?;
            self.context.Flush();
            // No host may wait for a signal that a lost device never makes.
            self.device.GetDeviceRemovedReason()?;
        }
        self.frames += 1;
        Ok(())
    }

    /// Before `device` draws the newest frame.
    pub fn wait_on(&mut self, device: &ID3D11Device) -> Result<()> {
        let index = match self.hosts.iter().position(|host| host.device == *device) {
            Some(index) => index,
            None => {
                let host = self.open(device)?;
                self.hosts.push(host);
                self.hosts.len() - 1
            }
        };
        let host = &mut self.hosts[index];
        if host.waits_for != self.frames {
            // SAFETY: a live context and a fence opened on its device.
            unsafe { host.context.Wait(&host.ready, self.frames) }?;
            host.waits_for = self.frames;
        }
        Ok(())
    }

    fn open(&self, device: &ID3D11Device) -> Result<Host> {
        let (released_on_angle, handle) = shared_fence(&self.device)?;
        Ok(Host {
            context: immediate_context(device)?,
            ready: open_fence(device, &self.ready_handle)?,
            waits_for: 0,
            released: open_fence(device, &handle)?,
            released_on_angle,
            releases: 0,
            device: device.clone(),
        })
    }
}

fn immediate_context(device: &ID3D11Device) -> Result<ID3D11DeviceContext4> {
    // SAFETY: a live device.
    unsafe { device.GetImmediateContext() }?.cast()
}

fn shared_fence(device: &ID3D11Device5) -> Result<(ID3D11Fence, OwnedHandle)> {
    let mut fence: Option<ID3D11Fence> = None;
    // SAFETY: a live device and a local out pointer.
    unsafe { device.CreateFence(0, D3D11_FENCE_FLAG_SHARED, &mut fence) }?;
    let fence = fence.ok_or_else(Error::empty)?;
    // SAFETY: a live fence made to be shared; the new handle has no other owner.
    let handle = unsafe {
        let handle = fence.CreateSharedHandle(None, GENERIC_ALL.0, None)?;
        OwnedHandle::from_raw_handle(handle.0)
    };
    Ok((fence, handle))
}

fn open_fence(device: &ID3D11Device, handle: &OwnedHandle) -> Result<ID3D11Fence> {
    let device: ID3D11Device5 = device.cast()?;
    let mut fence: Option<ID3D11Fence> = None;
    // SAFETY: a live device, a live fence handle and a local out pointer.
    unsafe { device.OpenSharedFence(HANDLE(handle.as_raw_handle()), &mut fence) }?;
    fence.ok_or_else(Error::empty)
}
