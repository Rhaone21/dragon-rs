//! Prints a few sensor samples; used to check the readings without the UI.

use std::{error::Error, thread::sleep, time::Duration};

use dragon_rs::sensors::Sensors;

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut sensors = Sensors::open()?;
    println!("firmware {}", sensors.firmware);
    for _ in 0..5 {
        sleep(Duration::from_secs(1));
        println!("{:?}", sensors.read()?);
    }
    Ok(())
}
