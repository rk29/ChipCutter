@gui @viewport @performance
Feature: Responsive 3D Viewport Navigation on Multi-Setup Projects
  As a CNC Machinist
  I want orbiting, panning, and zooming the 3D viewport to stay smooth and responsive
  So that inspecting complex multi-setup projects with simulated stock does not stutter or stall

  Scenario: Orbiting, panning, and zooming a carryover-chained multi-setup project stays within smooth interactive frame-rate bounds
    Given an open project with carryover-chained setups, sketches, generated toolpaths, and active 3D stock simulation
    When I continuously orbit, pan, and zoom the 3D viewport without modifying project parameters
    Then per-frame viewport redraw time stays within smooth interactive frame-rate bounds on a hardware GPU
