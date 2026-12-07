@cam @rotary
Feature: Box-Stock and Eccentric 4th-Axis Rotary Safety, Reach, Advisor, and Metrology
  As a CNC Machinist
  I want box-stock rotary roughing to start safely at the circumscribed corner radius with stock-aware skipping, eccentric simultaneous 4-axis finishing to reach undersides cleanly, the Machinability Advisor and cycle-time estimator to understand rotary kinematics, and rotary simulation to warn on off-axis polar voids while separating chuck holding stubs from part metrology
  So that rectangular-blank and eccentric multi-throw rotary parts machine safely, efficiently, and with trustworthy verification metrics

  Scenario: Box-stock rotary roughing starts from the circumscribed corner radius with stock-aware multi-depth skipping and zero corner crashes
    Given a 4th-axis rotary setup with an eccentric crankshaft inside rectangular box stock configured for multi-depth continuous spiral roughing
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then the first roughing cut starts within one stepdown of the circumscribed corner radius with stock-aware turn skipping and bounded plunges
    And 4th-axis rotary stock simulation removes substantial stock material
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: Off-axis simultaneous 4-axis finishing reaches eccentric cylinder undersides cleanly with zero gouges in volumetric rotary simulation
    Given a simultaneous 4th-axis setup with an eccentric multi-throw crankshaft inside box stock configured for roughing followed by ball-nose auto-tilt finishing
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then the simultaneous 4-axis finish pass dips below centerline with lateral reach
    And volumetric rotary stock simulation confirms gouges within tolerance and clean eccentric undersides
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: Rotary Machinability Advisor evaluates radial depth and preceding roughing allowance while rotary cycle-time estimates match simulation
    Given a rotary setup configured to test Machinability Advisor radial depth and preceding roughing allowance alongside a rotary cycle-time parity setup
    When I run the Machinability Advisor on the setup
    And I apply the recommended Machinability Advisor fixes
    And I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation for the setup
    Then the Machinability Advisor reports zero critical hazards
    And fixing the unroughed rotary finishing pass enables multiple depths and resolves critical findings
    And the generated rotary cycle time matches simulated cycle time within ten percent

  Scenario: Off-axis polar rotary simulation warns to use volumetric simulation and rotary metrology separates the chuck holding stub from the machined part
    Given an eccentric rotary part for polar centerline-void diagnostics and a turned shaft with an unmachined chuck holding stub inside box stock
    When I run 4th-axis rotary stock simulation for the setup
    And I run volumetric 3D stock simulation for the setup
    Then polar rotary simulation emits a non-critical centerline-void warning recommending volumetric simulation while volumetric rotary simulation emits none
    And stubbed-shaft rotary metrology separates holding-stub volume from part surface accuracy
    And 4th-axis rotary stock simulation reports zero collisions
