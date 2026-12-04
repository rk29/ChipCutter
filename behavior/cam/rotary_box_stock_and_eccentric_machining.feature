@cam @rotary
Feature: Box-Stock and Eccentric 4th-Axis Rotary Safety, Reach, Advisor, and Metrology
  As a CNC Machinist
  I want box-stock rotary roughing to start safely at the circumscribed corner radius with stock-aware skipping, eccentric simultaneous 4-axis finishing to reach undersides cleanly, the Machinability Advisor and cycle-time estimator to understand rotary kinematics, and rotary simulation to warn on off-axis polar voids while separating chuck holding stubs from part metrology
  So that rectangular-blank and eccentric multi-throw rotary parts machine safely, efficiently, and with trustworthy verification metrics

  Scenario: Box-stock rotary roughing starts from the circumscribed corner radius with stock-aware multi-depth skipping and zero corner crashes
    Given a 4th-axis rotary setup with an eccentric crankshaft inside rectangular box stock configured for multi-depth continuous spiral roughing
    When I generate box-stock rotary roughing toolpaths and simulate them in volumetric Tri-Dexel mode
    Then the first roughing cut starts within one stepdown of the circumscribed corner radius with stock-aware turn skipping, bounded plunges, and zero Tri-Dexel collisions

  Scenario: Off-axis simultaneous 4-axis finishing reaches eccentric cylinder undersides cleanly with zero gouges in Tri-Dexel simulation
    Given a simultaneous 4th-axis setup with an eccentric multi-throw crankshaft inside box stock configured for roughing followed by ball-nose auto-tilt finishing
    When I generate the eccentric rotary roughing and finishing toolpaths and verify undersides with volumetric Tri-Dexel simulation
    Then the simultaneous 4-axis finish pass dips below centerline with lateral reach and Tri-Dexel simulation confirms zero collisions, gouges within tolerance, and clean eccentric undersides

  Scenario: Rotary Machinability Advisor evaluates radial depth and preceding roughing allowance while rotary cycle-time estimates match simulation
    Given a rotary setup configured to test Machinability Advisor radial depth and preceding roughing allowance alongside a rotary cycle-time parity setup
    When I evaluate rotary Machinability Advisor findings, apply recommended fixes, and compare generated rotary cycle time against simulation
    Then the preceded finishing pass has zero critical advisor findings, fixing an unroughed finishing pass enables multiple depths, and generated rotary cycle time matches simulation within ten percent

  Scenario: Off-axis polar rotary simulation warns to use Tri-Dexel and rotary metrology separates the chuck holding stub from the machined part
    Given an eccentric rotary part for polar centerline-void diagnostics and a turned shaft with an unmachined chuck holding stub inside box stock
    When I run polar cylindrical and volumetric Tri-Dexel rotary simulations across both setups
    Then polar simulation emits a non-critical centerline-void warning recommending Tri-Dexel while Tri-Dexel emits none, and stubbed-shaft metrology separates holding-stub volume from part surface accuracy
