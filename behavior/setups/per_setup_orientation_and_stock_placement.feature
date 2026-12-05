@setups @orientation @simulation
Feature: Per-Setup Model Orientation and Arbitrary Stock Placement
  As a CNC Machinist
  I want to orient and position a shared 3D part model independently in each setup and rotate or translate raw stock freely with accurate volumetric verification
  So that multi-sided setups and tilted or offset blanks machine cleanly without duplicating CAD files or suffering rapid crashes

  Scenario: Independent per-setup model orientation and placement across two setups with volumetric stock carryover and Undo
    Given a two-setup project sharing one 3D part model with stock carryover from Setup 1 to Setup 2
    When I orient and position the part independently in Setup 1 and Setup 2 using arbitrary axis-angle rotation, direct Euler angles, and linear placement, simulate both setups, and invoke Undo
    Then Setup 1 and Setup 2 resolve independent part bounds without altering each other, two-setup volumetric carryover completes with zero crashes or gouges, and Undo restores the prior pose

  Scenario: Arbitrary rotated and translated stock orientation promotes volumetric simulation, clears oriented toolpaths, and round-trips in project files
    Given a setup with a 3D part model and raw stock ready for arbitrary orientation and placement
    When I rotate and translate the raw stock with an out-of-plane tilt, generate and simulate facing and 3D roughing toolpaths, and save and reload the project file
    Then tilted stock automatically selects volumetric stock simulation, facing and roughing clear the oriented blank with zero rapid crashes or gouges, and the reloaded project preserves the exact stock pose
