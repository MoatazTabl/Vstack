//! What Windows' Task Scheduler is told.

/// Each user has one, because it runs with the rights of that user.
pub fn name(user: &str) -> String {
    format!("Vstack network use {user}")
}

/// It never starts by itself, may run as long as Vstack does, and also on battery.
pub fn describe(program: &str, user: &str) -> String {
    let (program, user) = (escape(program), escape(user));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Tells Vstack how much each app uses the network. Delete it to be asked again.</Description>
  </RegistrationInfo>
  <Principals>
    <Principal id="User">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="User">
    <Exec>
      <Command>{program}</Command>
      <Arguments>saved</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_cannot_change_the_task() {
        let text = describe(r"C:\A&B</Command>\x.exe", "S-1-5-21-1");
        assert!(text.contains(r"<Command>C:\A&amp;B&lt;/Command&gt;\x.exe</Command>"));
        assert!(text.contains("<UserId>S-1-5-21-1</UserId>"));
        assert_eq!(text.matches("<Command>").count(), 1);
        assert_eq!(name("S-1-5-21-1"), "Vstack network use S-1-5-21-1");
    }
}
