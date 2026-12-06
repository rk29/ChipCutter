@setups @orientation @simulation
Feature: Per-Setup Model Orientation and Arbitrary Stock Placement
  As a CNC Machinist
  I want to orient and position a shared 3D part model independently in each setup and rotate or translate raw stock freely with accurate volumetric verification
  So that multi-sided setups and tilted or offset blanks machine cleanly without duplicating CAD files or suffering rapid crashes

  Scenario: Independent per-setup model orientation and placement across two setups with volumetric stock carryover and Undo
    Given a two-setup project sharing one 3D part model with stock carryover from Setup 1 to Setup 2
    When I orient and position the part in Setup 1 using axis-angle rotation and linear placement
    And I orient and position the part in Setup 2 independently using Euler angles and linear placement
    And I generate toolpaths for the setup
    And I run stock simulation across all setups
    And I invoke Undo to restore the prior model pose on Setup 2
    Then Setup 1 and Setup 2 resolve independent part bounds without altering each other
    And two-setup volumetric carryover reduces Setup 2 starting stock with zero critical crashes or gouges
    And Undo restores the prior model pose on Setup 2 without disturbing Setup 1

  Scenario: Arbitrary rotated and translated stock orientation promotes volumetric simulation, clears oriented toolpaths, and round-trips in project files
    Given a setup with a 3D part model and raw stock ready for arbitrary orientation and placement
    When I rotate and translate the raw stock with an out-of-plane tilt
    And I generate toolpaths for the setup
    And I run stock simulation for the setup
    And I save the project file to disk and reload it
    Then tilted stock automatically selects volumetric stock simulation
    And facing and 3D roughing clear the oriented blank with zero rapid crashes or gouges
    And the reloaded project preserves the exact raw stock pose
