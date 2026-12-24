//! Keeps NVIDIA's driver out of the program where KDE draws on another chip, as on many laptops. It is
//! only loaded there to find that out, and takes 18 MB.

use std::fs;
use std::path::Path;

use smithay_client_toolkit::delegate_dispatch2;
use smithay_client_toolkit::dmabuf::{DmabufFeedback, DmabufHandler, DmabufState};
use smithay_client_toolkit::reexports::client::globals::{GlobalListContents, registry_queue_init};
use smithay_client_toolkit::reexports::client::protocol::wl_buffer::WlBuffer;
use smithay_client_toolkit::reexports::client::protocol::wl_registry::{self, WlRegistry};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, QueueHandle};
use smithay_client_toolkit::reexports::protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1,
    zwp_linux_dmabuf_feedback_v1::ZwpLinuxDmabufFeedbackV1,
};

const SETTING: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
const MESA: &str = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";

/// Only while the program has a single thread, and before Qt starts.
pub fn choose() {
    if std::env::var_os(SETTING).is_none()
        && Path::new(MESA).exists()
        && driver().is_some_and(|driver| driver != "nvidia")
    {
        // SAFETY: no other thread can read the environment meanwhile, because there is none.
        unsafe { std::env::set_var(SETTING, MESA) }
    }
}

/// The driver of the chip that KDE draws on, if it tells.
fn driver() -> Option<String> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init(&conn).ok()?;
    let mut asked = Asked { state: DmabufState::new(&globals, &queue.handle()), chip: None };
    let feedback = asked.state.get_default_feedback(&queue.handle()).ok()?;
    queue.roundtrip(&mut asked).ok()?;
    feedback.destroy();
    let _ = conn.flush();
    let chip = asked.chip?;
    let link = format!("/sys/dev/char/{}:{}/device/driver", rustix::fs::major(chip), rustix::fs::minor(chip));
    Some(fs::read_link(link).ok()?.file_name()?.to_str()?.to_string())
}

struct Asked {
    state: DmabufState,
    chip: Option<u64>,
}

impl DmabufHandler for Asked {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.state
    }

    fn dmabuf_feedback(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpLinuxDmabufFeedbackV1,
        feedback: DmabufFeedback,
    ) {
        self.chip = Some(feedback.main_device());
    }

    // It never makes a buffer.
    fn created(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ZwpLinuxBufferParamsV1, _: WlBuffer) {}
    fn failed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ZwpLinuxBufferParamsV1) {}
    fn released(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlBuffer) {}
}

impl Dispatch<WlRegistry, GlobalListContents> for Asked {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_dispatch2!(Asked);
