@setups @orientation @simulation
Feature: Per-Setup Model Orientation and Arbitrary Stock Placement
  As a CNC Machinist
  I want to orient and position a shared 3D part model independently in each setup and rotate or translate raw stock freely with accurate volumetric verification
  So that multi-sided setups and tilted or offset blanks machine cleanly without duplicating CAD files or suffering rapid crashes

  Scenario: Orienting and positioning the shared part independently in Setup 1 and Setup 2 resolves separate bounds without cross-setup mutation
    Given a 3-axis setup with carryover-box stock
    When I position the part in Setup 1 using axis-angle orientation with linear placement
    And I position the part in Setup 2 using euler-angles orientation with linear placement
    Then Setup 1 and Setup 2 resolve independent part bounds without altering each other

  Scenario: Two-setup volumetric stock carryover reduces Setup 2 starting stock across independently posed setups
    Given a 3-axis setup with carryover-box stock
    And independent model poses are applied to Setup 1 and Setup 2
    And stock simulation targets all setups
    When I generate toolpaths for the setup
    And I run stock simulation
    Then two-setup volumetric carryover reduces Setup 2 starting stock with zero critical crashes or gouges

  Scenario: Undoing a Setup 2 model pose edit reverts Setup 2 to identity while preserving Setup 1 pose
    Given a 3-axis setup with carryover-box stock
    And independent model poses are applied to Setup 1 and Setup 2
    When I invoke undo
    Then Setup 2 model pose is at identity
    And Setup 1 model pose remains unchanged

  Scenario: Rotating and translating raw stock out of plane auto-selects volumetric simulation and clears oriented toolpaths
    Given a 3-axis setup with arbitrary-orientation-box stock
    And the raw stock is rotated and translated with an out-of-plane tilt
    When I generate toolpaths for the setup
    And I run stock simulation
    Then tilted stock automatically selects volumetric stock simulation
    And facing and 3D roughing clear the oriented blank with zero rapid crashes or gouges

  Scenario: Saving and reloading a tilted raw-stock setup preserves exact tilt angles and translation
    Given a 3-axis setup with arbitrary-orientation-box stock
    When I rotate and translate the raw stock with an out-of-plane tilt
    And I save the project file to disk and reload it
    Then reloading the saved project preserves the exact raw stock tilt angles and translation
