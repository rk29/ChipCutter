@cam @rotary
Feature: Box-Stock and Eccentric 4th-Axis Rotary Safety, Reach, Advisor, and Metrology
  As a CNC Machinist
  I want box-stock rotary roughing to start safely at the circumscribed corner radius with stock-aware skipping, eccentric simultaneous 4-axis finishing to reach undersides cleanly, the Machinability Advisor and cycle-time estimator to understand rotary kinematics, and rotary simulation to warn on off-axis polar voids while separating chuck holding stubs from part metrology
  So that rectangular-blank and eccentric multi-throw rotary parts machine safely, efficiently, and with trustworthy verification metrics

  Scenario Outline: Box-stock <op> roughing starts from the circumscribed corner radius with stock-aware multi-depth skipping and zero corner crashes
    Given a box-crankshaft 3D model
    And a 4-axis-rotary setup with rectangular-box-rotary stock
    And a <op> operation with a smaller-flat-endmill cutter
    And the box-stock rotary operation uses circumscribed multi-depth spiral roughing
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the first roughing cut starts within one stepdown of the circumscribed corner radius with stock-aware turn skipping and bounded plunges
    And 4th-axis rotary stock simulation removes substantial stock material
    And 4th-axis-rotary stock simulation reports zero collisions

    Examples:
      | op                |
      | rotary-2-linear   |
      | rotary-4-axis-sim |

  Scenario: Off-axis simultaneous 4-axis finishing reaches eccentric cylinder undersides cleanly with zero gouges in volumetric rotary simulation
    Given a eccentric-crankshaft 3D model
    And a 4-axis-rotary setup with rectangular-box-rotary stock
    And a rotary-2-linear operation with a smaller-flat-endmill cutter
    And the operation uses eccentric-multi-depth-roughing
    And a rotary-4-axis-sim operation with a smaller-ball-nose cutter
    And the operation uses eccentric-auto-tilt-finishing
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the simultaneous 4-axis finish pass dips below centerline with lateral reach
    And volumetric rotary stock simulation confirms gouges within tolerance and clean eccentric undersides
    And 4th-axis-rotary stock simulation reports zero collisions

  Scenario: Rotary Machinability Advisor reports zero critical hazards when rotary finishing is preceded by roughing
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And the rotary setup has a roughing operation followed by a finishing operation
    When I run the Machinability Advisor on the setup
    Then the Machinability Advisor reports zero-critical-hazards

  Scenario: Applying Machinability Advisor fixes on an unroughed single-depth rotary finishing pass enables multiple depths and resolves critical findings
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And the rotary setup has an unroughed single-depth finishing operation
    When I apply the recommended Machinability Advisor fixes
    Then fixing the unroughed rotary finishing pass enables multiple depths and resolves critical findings

  Scenario: Generated rotary cycle-time estimate matches 4th-axis stock simulation within ten percent
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the rotary-2-linear operation uses coarse multi-depth spiral passes for cycle-time parity
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the generated rotary cycle time matches simulated cycle time within ten percent

  Scenario: Off-axis polar rotary simulation emits a centerline-void warning recommending volumetric simulation while volumetric simulation emits none
    Given a eccentric-void-shaft 3D model
    And a 4-axis-rotary setup with rectangular-box-rotary stock
    And a rotary-2-linear operation with a flat-endmill cutter
    And the eccentric shaft setup is configured for polar versus volumetric void inspection
    And simulation engine is configured to rotary-4-axis
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation engine is configured to volumetric-3d
    When I run stock simulation
    Then polar rotary simulation emits a non-critical centerline-void warning recommending volumetric simulation
    And volumetric rotary simulation emits no centerline-void warning
    And 4th-axis-rotary stock simulation reports zero collisions

  Scenario: Stubbed-shaft rotary metrology separates the chuck holding stub volume from machined part surface accuracy
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with rectangular-box-rotary stock
    And a rotary-2-linear operation with a flat-endmill cutter
    And the stubbed shaft setup is configured for chuck-stub metrology separation
    And simulation engine is configured to rotary-4-axis
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation engine is configured to volumetric-3d
    When I run stock simulation
    Then stubbed-shaft rotary metrology separates holding-stub volume from part surface accuracy
    And 4th-axis-rotary stock simulation reports zero collisions
